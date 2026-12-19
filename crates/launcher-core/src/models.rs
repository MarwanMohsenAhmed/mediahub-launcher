//! Domain models, DTOs, and shell-agnostic event types.
//!
//! All types here derive `Serialize` and `Deserialize` so `shell-tauri` can pass
//! them across JSON IPC directly, while a future `shell-gpui` can consume the
//! exact same Rust structs in-process with zero serialization overhead.

use serde::{Deserialize, Serialize};

/// Preferred media download format requested by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadFormat {
    Video1080p,
    Video720p,
    Video480p,
    AudioOpus,
    AudioMp3,
}

impl DownloadFormat {
    /// Returns the typical container extension produced by the engine.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Video1080p | Self::Video720p | Self::Video480p => "mp4",
            Self::AudioOpus => "opus",
            Self::AudioMp3 => "mp3",
        }
    }
}

/// Search query passed from the UI shell to `LauncherService::search`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub limit: usize,
}

/// A single search hit returned by the engine (`MockEngine` or `mediahub-rs`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSearchResult {
    pub media_id: String,
    pub title: String,
    pub channel: String,
    pub duration_secs: u64,
    pub estimated_size_bytes: u64,
    pub thumbnail_accent: String,
    pub source_url: String,
    pub available_formats: Vec<DownloadFormat>,
}

/// Request to enqueue a new download job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnqueueRequest {
    pub media_id: String,
    pub title: String,
    pub channel: String,
    pub source_url: String,
    pub format: DownloadFormat,
    pub estimated_size_bytes: u64,
}

/// Lifecycle state of an individual download job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

/// Represents one item in the download queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadJob {
    pub job_id: String,
    pub media_id: String,
    pub title: String,
    pub channel: String,
    pub source_url: String,
    pub format: DownloadFormat,
    pub status: JobStatus,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub progress_percent: f32,
    pub speed_bytes_per_sec: u64,
    pub output_path: Option<String>,
    pub error_detail: Option<String>,
    pub created_at_epoch_ms: u64,
}

/// Aggregate progress metrics across the entire queue.
/// Computed in Rust so UI shells never have to re-sum byte counters.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueueSummary {
    pub total_jobs: usize,
    pub active_jobs: usize,
    pub queued_jobs: usize,
    pub paused_jobs: usize,
    pub completed_jobs: usize,
    pub failed_jobs: usize,
    pub total_bytes_downloaded: u64,
    pub total_bytes_expected: u64,
    pub overall_percent: f32,
    pub aggregate_speed_bytes_per_sec: u64,
}

/// Full point-in-time queue view returned on startup or manual refresh.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueueSnapshot {
    pub summary: QueueSummary,
    pub jobs: Vec<DownloadJob>,
}

/// A completed download indexed in the local Library view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    pub item_id: String,
    pub media_id: String,
    pub title: String,
    pub channel: String,
    pub format: DownloadFormat,
    pub file_size_bytes: u64,
    pub file_path: String,
    pub added_at_epoch_ms: u64,
}

/// Persistent user settings with weak-PC-safe defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    /// Directory where completed downloads are stored.
    pub download_dir: String,
    /// Weak-PC hardening profile (Ryzen 3 3400G / Vega 11 safe defaults).
    pub weak_pc_mode: bool,
    /// Maximum simultaneous downloads (clamped to 1..=2 when weak_pc_mode is true).
    pub max_concurrent_downloads: usize,
    /// Avoid AV1 video streams to prevent software-decode CPU spikes on Vega 11.
    pub avoid_av1: bool,
    /// Preferred default download format.
    pub default_format: DownloadFormat,
    /// Preferred engine language/region hints passed to `mediahub-rs` (`--hl` / `--gl`).
    pub engine_hl: String,
    pub engine_gl: String,
    /// Whether the user dismissed the closable side ad placeholder.
    pub ad_dismissed: bool,
    /// Interface language code ("ar" RTL default, "en" LTR); shells localize.
    #[serde(default = "default_ui_language")]
    pub ui_language: String,
}

/// Partial update payload applied atomically to persisted [`AppSettings`].
/// Prevents concurrent UI writes (e.g. dismissing the side ad) from clobbering
/// unsaved or recently saved settings fields.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsPatch {
    pub download_dir: Option<String>,
    pub weak_pc_mode: Option<bool>,
    pub max_concurrent_downloads: Option<usize>,
    pub avoid_av1: Option<bool>,
    pub default_format: Option<DownloadFormat>,
    pub engine_hl: Option<String>,
    pub engine_gl: Option<String>,
    pub ad_dismissed: Option<bool>,
    pub ui_language: Option<String>,
}

fn default_ui_language() -> String {
    "ar".to_string()
}

impl AppSettings {
    /// Creates sensible defaults tailored for an Arabic user on a weak PC.
    pub fn default_with_download_dir(download_dir: String) -> Self {
        Self {
            download_dir,
            weak_pc_mode: true,
            max_concurrent_downloads: 2,
            avoid_av1: true,
            default_format: DownloadFormat::Video720p,
            engine_hl: "ar".to_string(),
            engine_gl: "EG".to_string(),
            ad_dismissed: false,
            ui_language: default_ui_language(),
        }
    }

    /// Returns the effective concurrency limit respecting weak-PC hardening.
    pub fn effective_concurrency(&self) -> usize {
        let hard_cap = if self.weak_pc_mode { 2 } else { 4 };
        self.max_concurrent_downloads.clamp(1, hard_cap)
    }

    /// Returns the chunk size hint (512 KiB in weak-PC mode, 1 MiB otherwise).
    pub fn chunk_size_bytes(&self) -> usize {
        if self.weak_pc_mode {
            512 * 1024
        } else {
            1024 * 1024
        }
    }

    /// Applies a partial [`SettingsPatch`] in place.
    pub fn apply_patch(&mut self, patch: SettingsPatch) {
        if let Some(v) = patch.download_dir {
            self.download_dir = v;
        }
        if let Some(v) = patch.weak_pc_mode {
            self.weak_pc_mode = v;
        }
        if let Some(v) = patch.max_concurrent_downloads {
            self.max_concurrent_downloads = v;
        }
        if let Some(v) = patch.avoid_av1 {
            self.avoid_av1 = v;
        }
        if let Some(v) = patch.default_format {
            self.default_format = v;
        }
        if let Some(v) = patch.engine_hl {
            self.engine_hl = v;
        }
        if let Some(v) = patch.engine_gl {
            self.engine_gl = v;
        }
        if let Some(v) = patch.ad_dismissed {
            self.ad_dismissed = v;
        }
        if let Some(v) = patch.ui_language {
            self.ui_language = v;
        }
    }
}

/// Push events emitted by `LauncherService` to any subscribed UI shell.
///
/// Tagged enum serialization ensures clean, predictable handling in both
/// JavaScript (`event.type`) and future GPUI Rust match arms.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum LauncherEvent {
    /// Emitted when a single job changes state or reaches a throttled progress tick.
    JobUpdated {
        job: DownloadJob,
        summary: QueueSummary,
    },
    /// Emitted when jobs are added, cleared, or the whole queue changes structurally.
    QueueChanged(QueueSnapshot),
    /// Emitted when a completed download is added to or removed from the library.
    LibraryChanged(Vec<LibraryItem>),
    /// Emitted when settings are updated and persisted.
    SettingsChanged(AppSettings),
}
