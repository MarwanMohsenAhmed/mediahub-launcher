//! Bounded-concurrency download queue with throttled progress reporting.
//!
//! # Weak-PC Performance Design
//! - Concurrency is bounded via a `tokio::sync::Semaphore` (default: 2 permits
//!   when `weak_pc_mode` is enabled, matching `mediahub-rs --weak-pc`).
//! - Progress updates emitted to UI shells are throttled to at most once every
//!   250 ms (4 Hz) per job, preventing IPC and DOM churn on Ryzen 3 3400G.
//! - Overall queue progress is computed in Rust inside [`compute_summary`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::{broadcast, mpsc, watch, Mutex, RwLock, Semaphore};

use crate::engine::{
    EngineDownloadRequest, EnginePort, EngineProgress, EngineTransferOutcome, TransferSignal,
};
use crate::error::{LauncherError, Result};
use crate::library::LibraryStore;
use crate::models::{
    AppSettings, DownloadJob, EnqueueRequest, JobStatus, LauncherEvent, LibraryItem, QueueSnapshot,
    QueueSummary,
};

/// Minimum interval between progress events for the same job (4 Hz cap).
const PROGRESS_THROTTLE: Duration = Duration::from_millis(250);

/// Internal state of the download queue shared across async tasks.
pub struct DownloadQueue {
    engine: Arc<dyn EnginePort>,
    settings: Arc<RwLock<AppSettings>>,
    library_items: Arc<RwLock<Vec<LibraryItem>>>,
    library_store: LibraryStore,
    events_tx: broadcast::Sender<LauncherEvent>,
    jobs: Arc<Mutex<Vec<DownloadJob>>>,
    signals: Arc<Mutex<HashMap<String, watch::Sender<TransferSignal>>>>,
    semaphore: Arc<RwLock<Arc<Semaphore>>>,
    next_id: AtomicU64,
}

impl DownloadQueue {
    /// Creates a new download queue wired to the given engine, stores, and event bus.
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
            events_tx,
            jobs: Arc::new(Mutex::new(Vec::new())),
            signals: Arc::new(Mutex::new(HashMap::new())),
            semaphore: Arc::new(RwLock::new(Arc::new(Semaphore::new(
                initial_concurrency.max(1),
            )))),
            next_id: AtomicU64::new(1),
        })
    }

    /// Reconfigures the concurrency semaphore when settings change.
    /// Existing in-flight tasks finish cleanly; new tasks use the updated cap.
    pub async fn update_concurrency(&self, max_concurrent: usize) {
        let mut guard = self.semaphore.write().await;
        *guard = Arc::new(Semaphore::new(max_concurrent.max(1)));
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
            jobs.insert(0, job.clone());
            QueueSnapshot {
                summary: compute_summary(&jobs),
                jobs: jobs.clone(),
            }
        };

        let _ = self.events_tx.send(LauncherEvent::QueueChanged(snapshot));
        self.spawn_worker(job_id);
        Ok(job)
    }

    /// Requests a cooperative pause on an active or queued job.
    pub async fn pause_job(&self, job_id: &str) -> Result<DownloadJob> {
        {
            let signals = self.signals.lock().await;
            if let Some(tx) = signals.get(job_id) {
                let _ = tx.send(TransferSignal::Pause);
            }
        }

        let (updated, summary) = {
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
            (cloned, summary)
        };

        let _ = self.events_tx.send(LauncherEvent::JobUpdated {
            job: updated.clone(),
            summary,
        });
        Ok(updated)
    }

    /// Resumes a paused or failed job from its last recorded byte offset.
    pub async fn resume_job(self: &Arc<Self>, job_id: &str) -> Result<DownloadJob> {
        let (updated, summary) = {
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
            (cloned, summary)
        };

        let _ = self.events_tx.send(LauncherEvent::JobUpdated {
            job: updated.clone(),
            summary,
        });
        self.spawn_worker(job_id.to_string());
        Ok(updated)
    }

    /// Cancels a queued, active, or paused job.
    pub async fn cancel_job(&self, job_id: &str) -> Result<DownloadJob> {
        {
            let signals = self.signals.lock().await;
            if let Some(tx) = signals.get(job_id) {
                let _ = tx.send(TransferSignal::Cancel);
            }
        }

        let (updated, summary) = {
            let mut jobs = self.jobs.lock().await;
            let job = jobs
                .iter_mut()
                .find(|j| j.job_id == job_id)
                .ok_or_else(|| LauncherError::JobNotFound(job_id.to_string()))?;

            job.status = JobStatus::Canceled;
            job.speed_bytes_per_sec = 0;
            let cloned = job.clone();
            let summary = compute_summary(&jobs);
            (cloned, summary)
        };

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

        let _ = self
            .events_tx
            .send(LauncherEvent::QueueChanged(snapshot.clone()));
        snapshot
    }

    /// Spawns a bounded-concurrency worker task for a single job.
    fn spawn_worker(self: &Arc<Self>, job_id: String) {
        let queue = Arc::clone(self);
        tokio::spawn(async move {
            queue.run_job_worker(job_id).await;
        });
    }

    async fn run_job_worker(self: Arc<Self>, job_id: String) {
        let (signal_tx, signal_rx) = watch::channel(TransferSignal::Running);
        {
            let mut signals = self.signals.lock().await;
            signals.insert(job_id.clone(), signal_tx);
        }

        // Acquire a concurrency slot from the active semaphore.
        let sem = { self.semaphore.read().await.clone() };
        let _permit = match sem.acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => {
                self.cleanup_signal(&job_id).await;
                return;
            }
        };

        // Re-check job state after waiting for a slot (it may have been paused/canceled).
        let (engine_req, started_event) = {
            let settings = self.settings.read().await.clone();
            let mut jobs = self.jobs.lock().await;
            let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) else {
                drop(jobs);
                self.cleanup_signal(&job_id).await;
                return;
            };

            if job.status != JobStatus::Queued {
                drop(jobs);
                self.cleanup_signal(&job_id).await;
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
            };
            let event = LauncherEvent::JobUpdated {
                job: job.clone(),
                summary: compute_summary(&jobs),
            };
            (req, event)
        };

        let _ = self.events_tx.send(started_event);

        // Bounded channel for progress ticks from the engine.
        let (progress_tx, mut progress_rx) = mpsc::channel::<EngineProgress>(8);

        let jobs_ref = Arc::clone(&self.jobs);
        let events_ref = self.events_tx.clone();
        let job_id_for_progress = job_id.clone();

        // Dedicated lightweight aggregator that enforces the 4 Hz throttle.
        let progress_task = tokio::spawn(async move {
            let mut last_emit = Instant::now()
                .checked_sub(PROGRESS_THROTTLE)
                .unwrap_or_else(Instant::now);

            while let Some(tick) = progress_rx.recv().await {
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
        self.cleanup_signal(&job_id).await;

        match outcome {
            Ok(EngineTransferOutcome::Completed(output)) => {
                let (completed_job, summary) = {
                    let mut jobs = self.jobs.lock().await;
                    let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) else {
                        return;
                    };
                    job.status = JobStatus::Completed;
                    job.bytes_downloaded = output.final_size_bytes;
                    job.total_bytes = output.final_size_bytes;
                    job.progress_percent = 100.0;
                    job.speed_bytes_per_sec = 0;
                    job.output_path = Some(output.output_path.clone());
                    (job.clone(), compute_summary(&jobs))
                };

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
                    lib.insert(0, new_item);
                    lib.clone()
                };
                let _ = self.library_store.save(&updated_library).await;
                let _ = self
                    .events_tx
                    .send(LauncherEvent::LibraryChanged(updated_library));
            }
            Ok(EngineTransferOutcome::Paused { bytes_downloaded }) => {
                let event = {
                    let mut jobs = self.jobs.lock().await;
                    jobs.iter_mut().find(|j| j.job_id == job_id).map(|job| {
                        job.status = JobStatus::Paused;
                        job.bytes_downloaded = bytes_downloaded;
                        job.progress_percent = compute_percent(bytes_downloaded, job.total_bytes);
                        job.speed_bytes_per_sec = 0;
                        job.clone()
                    })
                };
                if let Some(job) = event {
                    let summary = {
                        let jobs = self.jobs.lock().await;
                        compute_summary(&jobs)
                    };
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
            Ok(EngineTransferOutcome::Canceled) => {
                // Already transitioned in `cancel_job`; ensure speed is zeroed.
                let event = {
                    let mut jobs = self.jobs.lock().await;
                    jobs.iter_mut().find(|j| j.job_id == job_id).map(|job| {
                        job.status = JobStatus::Canceled;
                        job.speed_bytes_per_sec = 0;
                        job.clone()
                    })
                };
                if let Some(job) = event {
                    let summary = {
                        let jobs = self.jobs.lock().await;
                        compute_summary(&jobs)
                    };
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
            Err(err) => {
                let event = {
                    let mut jobs = self.jobs.lock().await;
                    jobs.iter_mut().find(|j| j.job_id == job_id).map(|job| {
                        job.status = JobStatus::Failed;
                        job.speed_bytes_per_sec = 0;
                        job.error_detail = Some(err.to_string());
                        job.clone()
                    })
                };
                if let Some(job) = event {
                    let summary = {
                        let jobs = self.jobs.lock().await;
                        compute_summary(&jobs)
                    };
                    let _ = self
                        .events_tx
                        .send(LauncherEvent::JobUpdated { job, summary });
                }
            }
        }
    }

    async fn cleanup_signal(&self, job_id: &str) {
        let mut signals = self.signals.lock().await;
        signals.remove(job_id);
    }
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
