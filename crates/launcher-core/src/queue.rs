//! Bounded-concurrency download queue with generation-guarded workers,
//! crash-safe persistence, and throttled progress reporting.
//!
//! # Architectural Fixes
//! - **True dynamic concurrency cap (`ConcurrencyLimiter`)**: Uses a single
//!   `Mutex<LimiterState>` + `Notify` + RAII permit instead of swapping out a
//!   `Semaphore`, so changing `max_concurrent_downloads` at runtime can never
//!   allow `old_cap + new_cap` simultaneous downloads.
//! - **Per-job worker generations (`attempt_gen`)**: Every worker spawn gets a
//!   monotonically increasing generation ID. A stale worker exiting after a
//!   pause/resume or cancel can never overwrite a newer worker's state or remove
//!   its control signal.
//! - **Crash-safe queue persistence (`QueueStore`)**: Saves queue snapshots
//!   atomically to `<data_dir>/queue.json` and recovers in-flight jobs to
//!   `Paused` on restart.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::fs;
use tokio::sync::{broadcast, mpsc, watch, Mutex, Notify, RwLock};
use tokio::task::JoinHandle;
use tracing::warn;

use crate::engine::{
    EngineDownloadRequest, EnginePort, EngineProgress, EngineTransferOutcome, TransferSignal,
};
use crate::error::{LauncherError, Result};
use crate::io::atomic_write_string;
use crate::library::LibraryStore;
use crate::models::{
    AppSettings, DownloadJob, EnqueueRequest, JobStatus, LauncherEvent, LibraryItem, QueueSnapshot,
    QueueSummary,
};

/// Minimum interval between progress events for the same job (4 Hz cap).
const PROGRESS_THROTTLE: Duration = Duration::from_millis(250);
/// Maximum number of finished (completed/failed/canceled) jobs kept in history.
const MAX_FINISHED_HISTORY: usize = 200;

/// Dynamically resizable concurrency limiter backed by a single counter + `Notify`.
struct LimiterState {
    active: usize,
    limit: usize,
}

struct ConcurrencyLimiter {
    state: std::sync::Mutex<LimiterState>,
    notify: Notify,
}

struct ConcurrencyPermit {
    limiter: Arc<ConcurrencyLimiter>,
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.limiter.state.lock() {
            guard.active = guard.active.saturating_sub(1);
        }
        self.limiter.notify.notify_one();
    }
}

impl ConcurrencyLimiter {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            state: std::sync::Mutex::new(LimiterState {
                active: 0,
                limit: limit.max(1),
            }),
            notify: Notify::new(),
        })
    }

    async fn acquire(self: &Arc<Self>) -> ConcurrencyPermit {
        loop {
            let notified = self.notify.notified();
            {
                let mut guard = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if guard.active < guard.limit {
                    guard.active += 1;
                    return ConcurrencyPermit {
                        limiter: Arc::clone(self),
                    };
                }
            }
            notified.await;
        }
    }

    async fn set_limit(&self, new_limit: usize) {
        {
            let mut guard = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.limit = new_limit.max(1);
        }
        self.notify.notify_waiters();
    }
}

/// Manages atomic persistence of queue jobs to `<data_dir>/queue.json`.
#[derive(Debug, Clone)]
pub struct QueueStore {
    file_path: PathBuf,
}

impl QueueStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            file_path: data_dir.join("queue.json"),
        }
    }

    /// Loads persisted jobs and converts any interrupted `Downloading`/`Queued`
    /// jobs to `Paused` so restarts never silently drop or auto-blast transfers.
    pub async fn load_recovered(&self) -> Vec<DownloadJob> {
        match fs::read_to_string(&self.file_path).await {
            Ok(raw) => match serde_json::from_str::<Vec<DownloadJob>>(&raw) {
                Ok(mut jobs) => {
                    for job in &mut jobs {
                        if matches!(job.status, JobStatus::Downloading | JobStatus::Queued) {
                            job.status = JobStatus::Paused;
                            job.speed_bytes_per_sec = 0;
                        }
                    }
                    jobs
                }
                Err(err) => {
                    warn!(error = %err, "Failed to parse queue.json; starting with empty queue");
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        }
    }

    pub async fn save(&self, jobs: &[DownloadJob]) -> Result<()> {
        let serialized = serde_json::to_string_pretty(jobs)?;
        atomic_write_string(&self.file_path, &serialized).await
    }
}

struct ActiveWorker {
    gen: u64,
    signal_tx: watch::Sender<TransferSignal>,
    handle: JoinHandle<()>,
}

/// Internal state of the download queue shared across async tasks.
pub struct DownloadQueue {
    engine: Arc<dyn EnginePort>,
    settings: Arc<RwLock<AppSettings>>,
    library_items: Arc<RwLock<Vec<LibraryItem>>>,
    library_store: LibraryStore,
    queue_store: Option<QueueStore>,
    events_tx: broadcast::Sender<LauncherEvent>,
    jobs: Arc<Mutex<Vec<DownloadJob>>>,
    workers: Arc<Mutex<HashMap<String, ActiveWorker>>>,
    limiter: Arc<ConcurrencyLimiter>,
    next_id: AtomicU64,
    next_gen: AtomicU64,
}

impl DownloadQueue {
    /// Creates an in-memory download queue (kept for backwards compatibility).
    pub fn new(
        engine: Arc<dyn EnginePort>,
        settings: Arc<RwLock<AppSettings>>,
        library_items: Arc<RwLock<Vec<LibraryItem>>>,
        library_store: LibraryStore,
        events_tx: broadcast::Sender<LauncherEvent>,
        initial_concurrency: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            engine,
            settings,
            library_items,
            library_store,
            queue_store: None,
            events_tx,
            jobs: Arc::new(Mutex::new(Vec::new())),
            workers: Arc::new(Mutex::new(HashMap::new())),
            limiter: ConcurrencyLimiter::new(initial_concurrency),
            next_id: AtomicU64::new(1),
            next_gen: AtomicU64::new(1),
        })
    }

    /// Creates a persisted download queue initialized with recovered jobs.
    #[allow(clippy::too_many_arguments)]
    pub fn with_store(
        engine: Arc<dyn EnginePort>,
        settings: Arc<RwLock<AppSettings>>,
        library_items: Arc<RwLock<Vec<LibraryItem>>>,
        library_store: LibraryStore,
        queue_store: QueueStore,
        initial_jobs: Vec<DownloadJob>,
        events_tx: broadcast::Sender<LauncherEvent>,
        initial_concurrency: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            engine,
            settings,
            library_items,
            library_store,
            queue_store: Some(queue_store),
            events_tx,
            jobs: Arc::new(Mutex::new(initial_jobs)),
            workers: Arc::new(Mutex::new(HashMap::new())),
            limiter: ConcurrencyLimiter::new(initial_concurrency),
            next_id: AtomicU64::new(1),
            next_gen: AtomicU64::new(1),
        })
    }

    /// Reconfigures the concurrency cap dynamically without allowing over-subscription.
    pub async fn update_concurrency(&self, max_concurrent: usize) {
        self.limiter.set_limit(max_concurrent).await;
    }

    /// Returns `true` if any job is currently `Downloading` or `Queued`.
    pub async fn has_active_downloads(&self) -> bool {
        let jobs = self.jobs.lock().await;
        jobs.iter()
            .any(|j| matches!(j.status, JobStatus::Downloading | JobStatus::Queued))
    }

    /// Returns a consistent point-in-time snapshot of all jobs and overall summary.
    pub async fn snapshot(&self) -> QueueSnapshot {
        let jobs = self.jobs.lock().await;
        let summary = compute_summary(&jobs);
        QueueSnapshot {
            summary,
            jobs: jobs.clone(),
        }
    }

    /// Enqueues a new download job and spawns its managed background worker.
    /// Rejects duplicate active (`Queued`/`Downloading`/`Paused`) jobs for the
    /// same `(source_url, format)` pair.
    pub async fn enqueue(self: &Arc<Self>, req: EnqueueRequest) -> Result<DownloadJob> {
        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let now_ms = current_epoch_ms();
        let job_id = format!("job_{now_ms}_{seq}");

        let job = DownloadJob {
            job_id: job_id.clone(),
            media_id: req.media_id,
            title: req.title,
            channel: req.channel,
            source_url: req.source_url,
            format: req.format,
            status: JobStatus::Queued,
            bytes_downloaded: 0,
            total_bytes: req.estimated_size_bytes,
            progress_percent: 0.0,
            speed_bytes_per_sec: 0,
            output_path: None,
            error_detail: None,
            created_at_epoch_ms: now_ms,
        };

        let snapshot = {
            let mut jobs = self.jobs.lock().await;
            let duplicate = jobs.iter().any(|existing| {
                matches!(
                    existing.status,
                    JobStatus::Queued | JobStatus::Downloading | JobStatus::Paused
                ) && existing.source_url == job.source_url
                    && existing.format == job.format
            });
            if duplicate {
                return Err(LauncherError::DuplicateJob);
            }
            jobs.insert(0, job.clone());
            trim_finished_history(&mut jobs);
            QueueSnapshot {
                summary: compute_summary(&jobs),
                jobs: jobs.clone(),
            }
        };

        self.persist_jobs(&snapshot.jobs).await;
        let _ = self.events_tx.send(LauncherEvent::QueueChanged(snapshot));
        self.spawn_worker(job_id).await;
        Ok(job)
    }

    /// Requests a cooperative pause on an active or queued job.
    pub async fn pause_job(&self, job_id: &str) -> Result<DownloadJob> {
        let (updated, summary, persisted) = {
            let mut jobs = self.jobs.lock().await;
            let job = jobs
                .iter_mut()
                .find(|j| j.job_id == job_id)
                .ok_or_else(|| LauncherError::JobNotFound(job_id.to_string()))?;

            match job.status {
                JobStatus::Queued | JobStatus::Downloading => {
                    job.status = JobStatus::Paused;
                    job.speed_bytes_per_sec = 0;
                }
                other => {
                    return Err(LauncherError::InvalidStateTransition {
                        job_id: job_id.to_string(),
                        reason: format!("cannot pause job in state {other:?}"),
                    });
                }
            }
            let cloned = job.clone();
            let summary = compute_summary(&jobs);
            (cloned, summary, jobs.clone())
        };

        {
            let workers = self.workers.lock().await;
            if let Some(w) = workers.get(job_id) {
                let _ = w.signal_tx.send(TransferSignal::Pause);
            }
        }

        self.persist_jobs(&persisted).await;
        let _ = self.events_tx.send(LauncherEvent::JobUpdated {
            job: updated.clone(),
            summary,
        });
        Ok(updated)
    }

    /// Resumes a paused or failed job from its last recorded byte offset.
    /// Waits for any previous worker generation to stop before spawning a new one.
    pub async fn resume_job(self: &Arc<Self>, job_id: &str) -> Result<DownloadJob> {
        let (updated, summary, persisted) = {
            let mut jobs = self.jobs.lock().await;
            let job = jobs
                .iter_mut()
                .find(|j| j.job_id == job_id)
                .ok_or_else(|| LauncherError::JobNotFound(job_id.to_string()))?;

            match job.status {
                JobStatus::Paused | JobStatus::Failed => {
                    job.status = JobStatus::Queued;
                    job.error_detail = None;
                }
                other => {
                    return Err(LauncherError::InvalidStateTransition {
                        job_id: job_id.to_string(),
                        reason: format!("cannot resume job in state {other:?}"),
                    });
                }
            }
            let cloned = job.clone();
            let summary = compute_summary(&jobs);
            (cloned, summary, jobs.clone())
        };

        // Ensure any lingering previous worker for this job is terminated before spawning.
        if let Some(prev) = self.workers.lock().await.remove(job_id) {
            let _ = prev.signal_tx.send(TransferSignal::Pause);
            if tokio::time::timeout(Duration::from_secs(2), prev.handle)
                .await
                .is_err()
            {
                // Worker did not exit promptly; its stale generation ID guarantees
                // it cannot mutate state or remove the new worker's signal.
                warn!(job_id, "Previous worker did not stop cleanly before resume");
            }
        }

        self.persist_jobs(&persisted).await;
        let _ = self.events_tx.send(LauncherEvent::JobUpdated {
            job: updated.clone(),
            summary,
        });
        self.spawn_worker(job_id.to_string()).await;
        Ok(updated)
    }

    /// Cancels a queued, active, or paused job.
    /// Rejects canceling already-finished (`Completed`/`Failed`/`Canceled`) jobs.
    pub async fn cancel_job(&self, job_id: &str) -> Result<DownloadJob> {
        let (updated, summary, persisted) = {
            let mut jobs = self.jobs.lock().await;
            let job = jobs
                .iter_mut()
                .find(|j| j.job_id == job_id)
                .ok_or_else(|| LauncherError::JobNotFound(job_id.to_string()))?;

            match job.status {
                JobStatus::Queued | JobStatus::Downloading | JobStatus::Paused => {
                    job.status = JobStatus::Canceled;
                    job.speed_bytes_per_sec = 0;
                }
                other => {
                    return Err(LauncherError::InvalidStateTransition {
                        job_id: job_id.to_string(),
                        reason: format!("cannot cancel job in state {other:?}"),
                    });
                }
            }
            let cloned = job.clone();
            let summary = compute_summary(&jobs);
            (cloned, summary, jobs.clone())
        };

        {
            let workers = self.workers.lock().await;
            if let Some(w) = workers.get(job_id) {
                let _ = w.signal_tx.send(TransferSignal::Cancel);
            }
        }

        self.persist_jobs(&persisted).await;
        let _ = self.events_tx.send(LauncherEvent::JobUpdated {
            job: updated.clone(),
            summary,
        });
        Ok(updated)
    }

    /// Clears all completed, failed, and canceled jobs from the queue list.
    pub async fn clear_finished(&self) -> QueueSnapshot {
        let snapshot = {
            let mut jobs = self.jobs.lock().await;
            jobs.retain(|job| {
                matches!(
                    job.status,
                    JobStatus::Queued | JobStatus::Downloading | JobStatus::Paused
                )
            });
            QueueSnapshot {
                summary: compute_summary(&jobs),
                jobs: jobs.clone(),
            }
        };

        self.persist_jobs(&snapshot.jobs).await;
        let _ = self
            .events_tx
            .send(LauncherEvent::QueueChanged(snapshot.clone()));
        snapshot
    }

    /// Spawns a generation-tagged worker task for a single job.
    async fn spawn_worker(self: &Arc<Self>, job_id: String) {
        let gen = self.next_gen.fetch_add(1, Ordering::Relaxed);
        let (signal_tx, signal_rx) = watch::channel(TransferSignal::Running);
        let queue = Arc::clone(self);
        let worker_job_id = job_id.clone();

        let handle = tokio::spawn(async move {
            queue.run_job_worker(worker_job_id, gen, signal_rx).await;
        });

        let mut workers = self.workers.lock().await;
        if let Some(prev) = workers.insert(
            job_id,
            ActiveWorker {
                gen,
                signal_tx,
                handle,
            },
        ) {
            let _ = prev.signal_tx.send(TransferSignal::Pause);
            prev.handle.abort();
        }
    }

    async fn is_current_gen(&self, job_id: &str, gen: u64) -> bool {
        let workers = self.workers.lock().await;
        workers.get(job_id).is_some_and(|w| w.gen == gen)
    }

    async fn cleanup_worker(&self, job_id: &str, gen: u64) {
        let mut workers = self.workers.lock().await;
        if workers.get(job_id).is_some_and(|w| w.gen == gen) {
            workers.remove(job_id);
        }
    }

    async fn persist_jobs(&self, jobs: &[DownloadJob]) {
        if let Some(store) = &self.queue_store {
            if let Err(err) = store.save(jobs).await {
                warn!(error = %err, "Failed to persist queue.json");
            }
        }
    }

    async fn run_job_worker(
        self: Arc<Self>,
        job_id: String,
        gen: u64,
        signal_rx: watch::Receiver<TransferSignal>,
    ) {
        // Acquire a concurrency slot from the dynamic limiter.
        let _permit = self.limiter.acquire().await;

        if !self.is_current_gen(&job_id, gen).await {
            return;
        }

        // Re-check job state after waiting for a slot (it may have been paused/canceled).
        let (engine_req, started_event, persisted) = {
            let settings = self.settings.read().await.clone();
            let mut jobs = self.jobs.lock().await;
            let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) else {
                drop(jobs);
                self.cleanup_worker(&job_id, gen).await;
                return;
            };

            if job.status != JobStatus::Queued {
                drop(jobs);
                self.cleanup_worker(&job_id, gen).await;
                return;
            }

            job.status = JobStatus::Downloading;
            let req = EngineDownloadRequest {
                job_id: job.job_id.clone(),
                media_id: job.media_id.clone(),
                title: job.title.clone(),
                source_url: job.source_url.clone(),
                format: job.format,
                output_dir: settings.download_dir.clone(),
                estimated_size_bytes: job.total_bytes,
                weak_pc_mode: settings.weak_pc_mode,
                avoid_av1: settings.avoid_av1,
                chunk_size_bytes: settings.chunk_size_bytes(),
                start_offset_bytes: job.bytes_downloaded,
                engine_hl: settings.engine_hl.clone(),
                engine_gl: settings.engine_gl.clone(),
            };
            let event = LauncherEvent::JobUpdated {
                job: job.clone(),
                summary: compute_summary(&jobs),
            };
            (req, event, jobs.clone())
        };

        self.persist_jobs(&persisted).await;
        let _ = self.events_tx.send(started_event);

        // Bounded channel for progress ticks from the engine.
        let (progress_tx, mut progress_rx) = mpsc::channel::<EngineProgress>(8);

        let jobs_ref = Arc::clone(&self.jobs);
        let workers_ref = Arc::clone(&self.workers);
        let events_ref = self.events_tx.clone();
        let job_id_for_progress = job_id.clone();

        // Dedicated lightweight aggregator that enforces the 4 Hz throttle.
        let progress_task = tokio::spawn(async move {
            let mut last_emit = Instant::now()
                .checked_sub(PROGRESS_THROTTLE)
                .unwrap_or_else(Instant::now);

            while let Some(tick) = progress_rx.recv().await {
                let still_current = {
                    let workers = workers_ref.lock().await;
                    workers
                        .get(&job_id_for_progress)
                        .is_some_and(|w| w.gen == gen)
                };
                if !still_current {
                    break;
                }

                let is_complete = tick.total_bytes > 0 && tick.bytes_downloaded >= tick.total_bytes;
                let now = Instant::now();

                let mut jobs = jobs_ref.lock().await;
                if let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id_for_progress) {
                    if job.status != JobStatus::Downloading {
                        continue;
                    }
                    job.bytes_downloaded = tick.bytes_downloaded;
                    job.total_bytes = tick.total_bytes;
                    job.speed_bytes_per_sec = tick.speed_bytes_per_sec;
                    job.progress_percent = compute_percent(tick.bytes_downloaded, tick.total_bytes);

                    if is_complete || now.duration_since(last_emit) >= PROGRESS_THROTTLE {
                        last_emit = now;
                        let event = LauncherEvent::JobUpdated {
                            job: job.clone(),
                            summary: compute_summary(&jobs),
                        };
                        let _ = events_ref.send(event);
                    }
                }
            }
        });

        let outcome = self
            .engine
            .download(engine_req, progress_tx, signal_rx)
            .await;

        let _ = progress_task.await;

        // If a newer worker generation superseded us, exit without touching state or workers map.
        if !self.is_current_gen(&job_id, gen).await {
            return;
        }
        self.cleanup_worker(&job_id, gen).await;

        match outcome {
            Ok(EngineTransferOutcome::Completed(output)) => {
                let completed = {
                    let mut jobs = self.jobs.lock().await;
                    let found = jobs
                        .iter_mut()
                        .find(|j| j.job_id == job_id)
                        .and_then(|job| {
                            // Never overwrite a concurrent cancel/pause transition.
                            if job.status != JobStatus::Downloading {
                                return None;
                            }
                            job.status = JobStatus::Completed;
                            job.bytes_downloaded = output.final_size_bytes;
                            job.total_bytes = output.final_size_bytes;
                            job.progress_percent = 100.0;
                            job.speed_bytes_per_sec = 0;
                            job.output_path = Some(output.output_path.clone());
                            Some(job.clone())
                        });
                    if let Some(done_job) = found {
                        trim_finished_history(&mut jobs);
                        Some((done_job, compute_summary(&jobs), jobs.clone()))
                    } else {
                        None
                    }
                };

                let Some((completed_job, summary, persisted)) = completed else {
                    return;
                };

                self.persist_jobs(&persisted).await;
                let _ = self.events_tx.send(LauncherEvent::JobUpdated {
                    job: completed_job.clone(),
                    summary,
                });

                // Record completed item in the persisted library catalog.
                let new_item = LibraryItem {
                    item_id: format!("lib_{}", completed_job.job_id),
                    media_id: completed_job.media_id,
                    title: completed_job.title,
                    channel: completed_job.channel,
                    format: completed_job.format,
                    file_size_bytes: output.final_size_bytes,
                    file_path: output.output_path,
                    added_at_epoch_ms: current_epoch_ms(),
                };

                let updated_library = {
                    let mut lib = self.library_items.write().await;
                    LibraryStore::upsert_in_memory(&mut lib, new_item);
                    lib.clone()
                };
                if let Err(err) = self.library_store.save(&updated_library).await {
                    warn!(error = %err, "Failed to persist library.json");
                }
                let _ = self
                    .events_tx
                    .send(LauncherEvent::LibraryChanged(updated_library));
            }
            Ok(EngineTransferOutcome::Paused { bytes_downloaded }) => {
                let updated = {
                    let mut jobs = self.jobs.lock().await;
                    let found = jobs
                        .iter_mut()
                        .find(|j| j.job_id == job_id)
                        .and_then(|job| {
                            if matches!(job.status, JobStatus::Canceled | JobStatus::Completed) {
                                return None;
                            }
                            job.status = JobStatus::Paused;
                            job.bytes_downloaded = bytes_downloaded;
                            job.progress_percent =
                                compute_percent(bytes_downloaded, job.total_bytes);
                            job.speed_bytes_per_sec = 0;
                            Some(job.clone())
                        });
                    found.map(|j| (j, compute_summary(&jobs), jobs.clone()))
                };
                if let Some((job, summary, persisted)) = updated {
                    self.persist_jobs(&persisted).await;
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
            Ok(EngineTransferOutcome::Canceled) => {
                let updated = {
                    let mut jobs = self.jobs.lock().await;
                    let found = jobs
                        .iter_mut()
                        .find(|j| j.job_id == job_id)
                        .and_then(|job| {
                            if job.status == JobStatus::Completed {
                                return None;
                            }
                            job.status = JobStatus::Canceled;
                            job.speed_bytes_per_sec = 0;
                            Some(job.clone())
                        });
                    if let Some(j) = found {
                        trim_finished_history(&mut jobs);
                        Some((j, compute_summary(&jobs), jobs.clone()))
                    } else {
                        None
                    }
                };
                if let Some((job, summary, persisted)) = updated {
                    self.persist_jobs(&persisted).await;
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
            Err(err) => {
                let updated = {
                    let mut jobs = self.jobs.lock().await;
                    let found = jobs
                        .iter_mut()
                        .find(|j| j.job_id == job_id)
                        .and_then(|job| {
                            if matches!(
                                job.status,
                                JobStatus::Canceled | JobStatus::Paused | JobStatus::Completed
                            ) {
                                return None;
                            }
                            job.status = JobStatus::Failed;
                            job.speed_bytes_per_sec = 0;
                            job.error_detail = Some(err.to_string());
                            Some(job.clone())
                        });
                    if let Some(j) = found {
                        trim_finished_history(&mut jobs);
                        Some((j, compute_summary(&jobs), jobs.clone()))
                    } else {
                        None
                    }
                };
                if let Some((job, summary, persisted)) = updated {
                    self.persist_jobs(&persisted).await;
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
        }
    }
}

/// Evicts oldest finished jobs (`Completed`/`Failed`/`Canceled`) when their
/// count exceeds `MAX_FINISHED_HISTORY`.
fn trim_finished_history(jobs: &mut Vec<DownloadJob>) {
    let mut finished_seen = 0usize;
    jobs.retain(|job| {
        if matches!(
            job.status,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Canceled
        ) {
            finished_seen += 1;
            finished_seen <= MAX_FINISHED_HISTORY
        } else {
            true
        }
    });
}

/// Computes bounded percentage in `0.0..=100.0`.
pub fn compute_percent(downloaded: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    let ratio = (downloaded as f64 / total as f64) * 100.0;
    (ratio as f32).clamp(0.0, 100.0)
}

/// Computes aggregate queue statistics in a single linear pass.
pub fn compute_summary(jobs: &[DownloadJob]) -> QueueSummary {
    let mut summary = QueueSummary {
        total_jobs: jobs.len(),
        ..QueueSummary::default()
    };

    for job in jobs {
        match job.status {
            JobStatus::Queued => summary.queued_jobs += 1,
            JobStatus::Downloading => {
                summary.active_jobs += 1;
                summary.aggregate_speed_bytes_per_sec = summary
                    .aggregate_speed_bytes_per_sec
                    .saturating_add(job.speed_bytes_per_sec);
            }
            JobStatus::Paused => summary.paused_jobs += 1,
            JobStatus::Completed => summary.completed_jobs += 1,
            JobStatus::Failed => summary.failed_jobs += 1,
            JobStatus::Canceled => {}
        }

        if job.status != JobStatus::Canceled {
            summary.total_bytes_downloaded = summary
                .total_bytes_downloaded
                .saturating_add(job.bytes_downloaded);
            summary.total_bytes_expected =
                summary.total_bytes_expected.saturating_add(job.total_bytes);
        }
    }

    summary.overall_percent =
        compute_percent(summary.total_bytes_downloaded, summary.total_bytes_expected);
    summary
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DownloadFormat, MediaSearchResult};
    use async_trait::async_trait;
    use std::sync::atomic::AtomicUsize;

    /// Instrumented test engine that tracks peak concurrent downloads.
    struct ConcurrencyProbeEngine {
        active: Arc<AtomicUsize>,
        peak: Arc<AtomicUsize>,
        delay: Duration,
    }

    #[async_trait]
    impl EnginePort for ConcurrencyProbeEngine {
        fn engine_name(&self) -> &'static str {
            "probe-engine"
        }

        async fn search(
            &self,
            _query: &str,
            _limit: usize,
            _settings: &AppSettings,
        ) -> Result<Vec<MediaSearchResult>> {
            Ok(Vec::new())
        }

        async fn download(
            &self,
            req: EngineDownloadRequest,
            _progress_tx: mpsc::Sender<EngineProgress>,
            mut signal_rx: watch::Receiver<TransferSignal>,
        ) -> Result<EngineTransferOutcome> {
            let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(cur, Ordering::SeqCst);

            let res = tokio::select! {
                _ = tokio::time::sleep(self.delay) => {
                    Ok(EngineTransferOutcome::Completed(crate::engine::EngineDownloadOutput {
                        output_path: format!("/tmp/{}.mp4", req.job_id),
                        final_size_bytes: 1024,
                    }))
                }
                _ = signal_rx.changed() => {
                    match *signal_rx.borrow() {
                        TransferSignal::Pause => Ok(EngineTransferOutcome::Paused { bytes_downloaded: 512 }),
                        TransferSignal::Cancel => Ok(EngineTransferOutcome::Canceled),
                        TransferSignal::Running => Ok(EngineTransferOutcome::Canceled),
                    }
                }
            };

            self.active.fetch_sub(1, Ordering::SeqCst);
            res
        }
    }

    fn test_req(id: &str) -> EnqueueRequest {
        EnqueueRequest {
            media_id: id.into(),
            title: format!("Title {id}"),
            channel: "Channel".into(),
            source_url: format!("https://example.com/watch?v={id}"),
            format: DownloadFormat::Video720p,
            estimated_size_bytes: 1024,
        }
    }

    #[tokio::test]
    async fn dynamic_concurrency_update_never_oversubscribes() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mh_q_conc_{}", current_epoch_ms()));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(ConcurrencyProbeEngine {
            active: Arc::clone(&active),
            peak: Arc::clone(&peak),
            delay: Duration::from_millis(60),
        });
        let settings = Arc::new(RwLock::new(AppSettings::default_with_download_dir(
            dir.to_string_lossy().into_owned(),
        )));
        let lib_items = Arc::new(RwLock::new(Vec::new()));
        let lib_store = LibraryStore::new(&dir);
        let (tx, _) = broadcast::channel(64);
        let q = DownloadQueue::new(engine, settings, lib_items, lib_store, tx, 2);

        // Enqueue 4 jobs while cap = 2, then call update_concurrency(2) mid-flight.
        for i in 0..4 {
            q.enqueue(test_req(&format!("v{i}"))).await?;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
        q.update_concurrency(2).await;
        tokio::time::sleep(Duration::from_millis(200)).await;

        assert!(
            peak.load(Ordering::SeqCst) <= 2,
            "peak concurrency exceeded cap: {}",
            peak.load(Ordering::SeqCst)
        );
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn duplicate_active_enqueue_is_rejected_and_cancel_completed_is_rejected() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mh_q_dup_{}", current_epoch_ms()));
        let engine = Arc::new(ConcurrencyProbeEngine {
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            delay: Duration::from_millis(20),
        });
        let settings = Arc::new(RwLock::new(AppSettings::default_with_download_dir(
            dir.to_string_lossy().into_owned(),
        )));
        let lib_items = Arc::new(RwLock::new(Vec::new()));
        let lib_store = LibraryStore::new(&dir);
        let (tx, _) = broadcast::channel(64);
        let q = DownloadQueue::new(engine, settings, lib_items, lib_store, tx, 2);

        let job = q.enqueue(test_req("dup1")).await?;
        // Second enqueue while active must fail with DuplicateJob.
        let dup_err = q.enqueue(test_req("dup1")).await;
        assert!(matches!(dup_err, Err(LauncherError::DuplicateJob)));

        tokio::time::sleep(Duration::from_millis(60)).await;
        // Canceling an already-completed job must fail with InvalidStateTransition.
        let cancel_err = q.cancel_job(&job.job_id).await;
        assert!(matches!(
            cancel_err,
            Err(LauncherError::InvalidStateTransition { .. })
        ));

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn pause_resume_does_not_spawn_duplicate_workers() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mh_q_pr_{}", current_epoch_ms()));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(ConcurrencyProbeEngine {
            active: Arc::clone(&active),
            peak: Arc::clone(&peak),
            delay: Duration::from_millis(80),
        });
        let settings = Arc::new(RwLock::new(AppSettings::default_with_download_dir(
            dir.to_string_lossy().into_owned(),
        )));
        let lib_items = Arc::new(RwLock::new(Vec::new()));
        let lib_store = LibraryStore::new(&dir);
        let (tx, _) = broadcast::channel(64);
        let q = DownloadQueue::new(engine, settings, lib_items, lib_store, tx, 2);

        let job = q.enqueue(test_req("pr1")).await?;
        tokio::time::sleep(Duration::from_millis(15)).await;
        q.pause_job(&job.job_id).await?;
        q.resume_job(&job.job_id).await?;
        tokio::time::sleep(Duration::from_millis(150)).await;

        assert_eq!(peak.load(Ordering::SeqCst), 1);
        let snap = q.snapshot().await;
        assert_eq!(snap.summary.completed_jobs, 1);

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
