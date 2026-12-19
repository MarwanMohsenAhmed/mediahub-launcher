//! Top-level shell-agnostic facade (`LauncherService`).
//!
//! This struct is the **exact GPUI-swap boundary**:
//! - `crates/shell-tauri` holds `Arc<LauncherService>` in Tauri's managed state
//!   and exposes thin `#[tauri::command]` wrappers + one event forwarder.
//! - A future `crates/shell-gpui` holds the exact same `Arc<LauncherService>`
//!   and subscribes to `service.subscribe()` with zero changes here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{broadcast, RwLock};

use crate::engine::EnginePort;
use crate::error::{LauncherError, Result};
use crate::library::LibraryStore;
use crate::models::{
    AppSettings, DownloadJob, EnqueueRequest, LauncherEvent, LibraryItem, MediaSearchResult,
    QueueSnapshot, SearchQuery, SettingsPatch,
};
use crate::queue::{DownloadQueue, QueueStore};
use crate::settings::SettingsStore;

/// Capacity of the broadcast channel for shell push events.
const EVENT_BUS_CAPACITY: usize = 64;

/// Single entry point for all MediaHub Launcher business logic and state.
pub struct LauncherService {
    data_dir: PathBuf,
    engine: Arc<dyn EnginePort>,
    settings_store: SettingsStore,
    settings: Arc<RwLock<AppSettings>>,
    library_store: LibraryStore,
    library_items: Arc<RwLock<Vec<LibraryItem>>>,
    queue: Arc<DownloadQueue>,
    events_tx: broadcast::Sender<LauncherEvent>,
}

impl LauncherService {
    /// Initializes persistent stores, loads saved state (recovering any
    /// interrupted downloads to `Paused`), and wires the queue.
    pub async fn new(
        data_dir: PathBuf,
        default_download_dir: String,
        engine: Arc<dyn EnginePort>,
    ) -> Self {
        let settings_store = SettingsStore::new(&data_dir);
        let initial_settings = settings_store.load_or_default(default_download_dir).await;
        let initial_concurrency = initial_settings.effective_concurrency();
        let settings = Arc::new(RwLock::new(initial_settings));

        let library_store = LibraryStore::new(&data_dir);
        let initial_library = library_store.load().await;
        let library_items = Arc::new(RwLock::new(initial_library));

        let queue_store = QueueStore::new(&data_dir);
        let recovered_jobs = queue_store.load_recovered().await;

        let (events_tx, _) = broadcast::channel(EVENT_BUS_CAPACITY);

        let queue = DownloadQueue::with_store(
            Arc::clone(&engine),
            Arc::clone(&settings),
            Arc::clone(&library_items),
            library_store.clone(),
            queue_store,
            recovered_jobs,
            events_tx.clone(),
            initial_concurrency,
        );

        Self {
            data_dir,
            engine,
            settings_store,
            settings,
            library_store,
            library_items,
            queue,
            events_tx,
        }
    }

    /// Returns the launcher's persistent data directory.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Returns the active engine name (e.g. `"mock-engine"` or `"mediahub-rs (mh binary)"`).
    pub fn engine_name(&self) -> &'static str {
        self.engine.engine_name()
    }

    /// Subscribes a UI shell (Tauri event bridge or GPUI view) to push events.
    pub fn subscribe(&self) -> broadcast::Receiver<LauncherEvent> {
        self.events_tx.subscribe()
    }

    /// Searches media through the active [`EnginePort`].
    pub async fn search(&self, query: SearchQuery) -> Result<Vec<MediaSearchResult>> {
        let settings = self.settings.read().await.clone();
        let limit = if query.limit == 0 { 10 } else { query.limit };
        self.engine.search(&query.text, limit, &settings).await
    }

    /// Enqueues a new download job.
    pub async fn enqueue(&self, req: EnqueueRequest) -> Result<DownloadJob> {
        self.queue.enqueue(req).await
    }

    /// Pauses an active or queued download job.
    pub async fn pause_job(&self, job_id: &str) -> Result<DownloadJob> {
        self.queue.pause_job(job_id).await
    }

    /// Resumes a paused or failed download job.
    pub async fn resume_job(&self, job_id: &str) -> Result<DownloadJob> {
        self.queue.resume_job(job_id).await
    }

    /// Cancels a download job.
    pub async fn cancel_job(&self, job_id: &str) -> Result<DownloadJob> {
        self.queue.cancel_job(job_id).await
    }

    /// Clears finished (completed/failed/canceled) jobs from the queue.
    pub async fn clear_finished(&self) -> QueueSnapshot {
        self.queue.clear_finished().await
    }

    /// Returns the current queue snapshot (all jobs + aggregate progress).
    pub async fn get_queue_snapshot(&self) -> QueueSnapshot {
        self.queue.snapshot().await
    }

    /// Returns all completed items stored in the local library.
    pub async fn get_library(&self) -> Vec<LibraryItem> {
        self.library_items.read().await.clone()
    }

    /// Removes an entry from the library index and persists the change.
    pub async fn remove_library_item(&self, item_id: &str) -> Result<Vec<LibraryItem>> {
        let updated = {
            let mut items = self.library_items.write().await;
            LibraryStore::remove_in_memory(&mut items, item_id)?;
            items.clone()
        };
        self.library_store.save(&updated).await?;
        let _ = self
            .events_tx
            .send(LauncherEvent::LibraryChanged(updated.clone()));
        Ok(updated)
    }

    pub async fn check_engine_update(&self) -> Result<crate::engine_update::EngineUpdateStatus> {
        crate::engine_update::check_engine_update(&self.data_dir).await
    }

    pub async fn apply_engine_update(&self) -> Result<crate::engine_update::EngineUpdateStatus> {
        if self.queue.has_active_downloads().await {
            return Err(LauncherError::EngineFailure(
                "cannot update engine while downloads are active; pause or finish them first"
                    .into(),
            ));
        }
        crate::engine_update::apply_engine_update(&self.data_dir).await
    }

    pub async fn rollback_engine_update(&self) -> Result<crate::engine_update::EngineUpdateStatus> {
        if self.queue.has_active_downloads().await {
            return Err(LauncherError::EngineFailure(
                "cannot roll back engine while downloads are active; pause or finish them first"
                    .into(),
            ));
        }
        crate::engine_update::rollback_engine_update(&self.data_dir).await
    }

    pub fn engine_update_status(&self) -> crate::engine_update::EngineUpdateStatus {
        crate::engine_update::local_status(&self.data_dir)
    }

    /// Returns the current application settings.
    pub async fn get_settings(&self) -> AppSettings {
        self.settings.read().await.clone()
    }

    /// Validates, persists, and applies updated application settings.
    pub async fn update_settings(&self, mut next: AppSettings) -> Result<AppSettings> {
        if next.weak_pc_mode && next.max_concurrent_downloads > 2 {
            next.max_concurrent_downloads = 2;
        }

        self.settings_store.save(&next).await?;
        let effective = next.effective_concurrency();
        {
            let mut guard = self.settings.write().await;
            *guard = next.clone();
        }
        self.queue.update_concurrency(effective).await;
        let _ = self
            .events_tx
            .send(LauncherEvent::SettingsChanged(next.clone()));
        Ok(next)
    }

    /// Applies a partial [`SettingsPatch`] atomically without clobbering other fields.
    pub async fn patch_settings(&self, patch: SettingsPatch) -> Result<AppSettings> {
        let mut next = self.settings.read().await.clone();
        next.apply_patch(patch);
        self.update_settings(next).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MockEngine;
    use crate::models::{DownloadFormat, JobStatus};
    use std::time::Duration;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("mediahub_launcher_test_{label}_{nanos}"))
    }

    #[tokio::test]
    async fn search_and_enqueue_completes_into_library() -> Result<()> {
        let dir = unique_temp_dir("flow");
        let engine = Arc::new(MockEngine::with_tick_interval(Duration::from_millis(5)));
        let svc =
            LauncherService::new(dir.clone(), dir.to_string_lossy().into_owned(), engine).await;

        let hits = svc
            .search(SearchQuery {
                text: "Rust".to_string(),
                limit: 5,
            })
            .await?;
        assert!(!hits.is_empty());

        let first = &hits[0];
        let job = svc
            .enqueue(EnqueueRequest {
                media_id: first.media_id.clone(),
                title: first.title.clone(),
                channel: first.channel.clone(),
                source_url: first.source_url.clone(),
                format: DownloadFormat::Video720p,
                estimated_size_bytes: 8 * 1024 * 1024,
            })
            .await?;
        assert_eq!(job.status, JobStatus::Queued);

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        let (snap, library) = loop {
            let snap = svc.get_queue_snapshot().await;
            let library = svc.get_library().await;
            if snap.summary.completed_jobs == 1 && library.len() == 1 {
                break (snap, library);
            }
            if tokio::time::Instant::now() >= deadline {
                break (snap, library);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };

        assert_eq!(snap.summary.completed_jobs, 1);
        assert!((snap.summary.overall_percent - 100.0).abs() < 0.01);
        assert_eq!(library.len(), 1);

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn weak_pc_mode_clamps_concurrency_to_two() -> Result<()> {
        let dir = unique_temp_dir("settings");
        let engine = Arc::new(MockEngine::with_tick_interval(Duration::from_millis(5)));
        let svc =
            LauncherService::new(dir.clone(), dir.to_string_lossy().into_owned(), engine).await;

        let mut cfg = svc.get_settings().await;
        cfg.weak_pc_mode = true;
        cfg.max_concurrent_downloads = 6;
        cfg.ad_dismissed = true;

        let saved = svc.update_settings(cfg).await?;
        assert_eq!(saved.max_concurrent_downloads, 2);
        assert!(saved.ad_dismissed);

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn patch_settings_preserves_other_fields() -> Result<()> {
        let dir = unique_temp_dir("patch");
        let engine = Arc::new(MockEngine::with_tick_interval(Duration::from_millis(5)));
        let svc =
            LauncherService::new(dir.clone(), dir.to_string_lossy().into_owned(), engine).await;

        let mut cfg = svc.get_settings().await;
        cfg.ui_language = "en".into();
        svc.update_settings(cfg).await?;

        let patched = svc
            .patch_settings(SettingsPatch {
                ad_dismissed: Some(true),
                ..SettingsPatch::default()
            })
            .await?;
        assert!(patched.ad_dismissed);
        assert_eq!(patched.ui_language, "en");

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn queue_recovers_interrupted_jobs_as_paused_on_restart() -> Result<()> {
        let dir = unique_temp_dir("recover");
        let engine = Arc::new(MockEngine::with_tick_interval(Duration::from_millis(200)));
        {
            let svc = LauncherService::new(
                dir.clone(),
                dir.to_string_lossy().into_owned(),
                engine.clone(),
            )
            .await;
            let _ = svc
                .enqueue(EnqueueRequest {
                    media_id: "m1".into(),
                    title: "Test".into(),
                    channel: "Ch".into(),
                    source_url: "https://example.com/1".into(),
                    format: DownloadFormat::Video720p,
                    estimated_size_bytes: 1024 * 1024,
                })
                .await?;
            let queue_path = dir.join("queue.json");
            let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
            while !queue_path.exists() && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        // Simulate app restart with same data_dir.
        let svc2 =
            LauncherService::new(dir.clone(), dir.to_string_lossy().into_owned(), engine).await;
        let snap = svc2.get_queue_snapshot().await;
        assert_eq!(snap.jobs.len(), 1);
        assert_eq!(snap.jobs[0].status, JobStatus::Paused);

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[tokio::test]
    async fn engine_update_rejected_while_download_is_active() -> Result<()> {
        let dir = unique_temp_dir("active_upd");
        let engine = Arc::new(MockEngine::with_tick_interval(Duration::from_millis(200)));
        let svc =
            LauncherService::new(dir.clone(), dir.to_string_lossy().into_owned(), engine).await;

        let _ = svc
            .enqueue(EnqueueRequest {
                media_id: "m1".into(),
                title: "Test".into(),
                channel: "Ch".into(),
                source_url: "https://example.com/2".into(),
                format: DownloadFormat::Video720p,
                estimated_size_bytes: 1024 * 1024,
            })
            .await?;

        assert!(svc.apply_engine_update().await.is_err());
        assert!(svc.rollback_engine_update().await.is_err());

        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
