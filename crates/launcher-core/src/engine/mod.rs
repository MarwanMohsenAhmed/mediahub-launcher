//! Engine abstraction boundary (`EnginePort`).
//!
//! `launcher-core` never calls `mediahub-rs` concrete types directly from queue
//! or service code. Instead, it depends on [`EnginePort`], allowing:
//! 1. Standalone builds and deterministic tests via [`MockEngine`].
//! 2. Production integration with the external `mediahub-rs` crate via
//!    [`mediahub_adapter::MediaHubAdapter`] when `--features mediahub-engine` is active.

pub mod mock;

#[cfg(feature = "mediahub-engine")]
pub mod mediahub_adapter;

use async_trait::async_trait;
use tokio::sync::{mpsc, watch};

use crate::error::Result;
use crate::models::{AppSettings, DownloadFormat, MediaSearchResult};

pub use mock::MockEngine;

/// Normalized download request passed from `DownloadQueue` into the engine.
#[derive(Debug, Clone)]
pub struct EngineDownloadRequest {
    pub job_id: String,
    pub media_id: String,
    pub title: String,
    pub source_url: String,
    pub format: DownloadFormat,
    pub output_dir: String,
    pub estimated_size_bytes: u64,
    pub weak_pc_mode: bool,
    pub avoid_av1: bool,
    pub chunk_size_bytes: usize,
    pub start_offset_bytes: u64,
    pub engine_hl: String,
    pub engine_gl: String,
}

/// Incremental progress update reported by the engine during a transfer.
#[derive(Debug, Clone, Copy)]
pub struct EngineProgress {
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
}

/// Final artifact metadata returned when an engine download succeeds.
#[derive(Debug, Clone)]
pub struct EngineDownloadOutput {
    pub output_path: String,
    pub final_size_bytes: u64,
}

/// Cooperative control signal sent from the queue to an active engine task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferSignal {
    Running,
    Pause,
    Cancel,
}

/// Outcome of a single engine download attempt.
#[derive(Debug, Clone)]
pub enum EngineTransferOutcome {
    Completed(EngineDownloadOutput),
    Paused { bytes_downloaded: u64 },
    Canceled,
}

/// Async port separating the launcher core from the underlying download engine.
#[async_trait]
pub trait EnginePort: Send + Sync {
    /// Human-readable identifier of the active engine implementation.
    fn engine_name(&self) -> &'static str;

    /// Searches for media matching `query` using engine locale/region settings.
    async fn search(
        &self,
        query: &str,
        limit: usize,
        settings: &AppSettings,
    ) -> Result<Vec<MediaSearchResult>>;

    /// Executes a single download, pushing progress updates to `progress_tx` and
    /// honoring cooperative pause/cancel signals from `signal_rx`.
    async fn download(
        &self,
        request: EngineDownloadRequest,
        progress_tx: mpsc::Sender<EngineProgress>,
        signal_rx: watch::Receiver<TransferSignal>,
    ) -> Result<EngineTransferOutcome>;
}
