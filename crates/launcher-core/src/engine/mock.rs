//! Deterministic mock implementation of [`EnginePort`].
//!
//! Used by the first working vertical slice and unit tests so the launcher can
//! be built, tested, and exercised end-to-end without requiring a live network
//! connection or a local `mediahub-rs` checkout.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{mpsc, watch};

use crate::engine::{
    EngineDownloadOutput, EngineDownloadRequest, EnginePort, EngineProgress, EngineTransferOutcome,
    TransferSignal,
};
use crate::error::{LauncherError, Result};
use crate::models::{AppSettings, DownloadFormat, MediaSearchResult};

/// Built-in mock engine that simulates search and chunked downloads.
#[derive(Debug, Clone)]
pub struct MockEngine {
    /// Delay per simulated chunk tick (kept short in tests, realistic in UI).
    tick_interval: Duration,
}

impl Default for MockEngine {
    fn default() -> Self {
        Self {
            tick_interval: Duration::from_millis(180),
        }
    }
}

impl MockEngine {
    /// Creates a mock engine with a custom tick interval (useful for fast unit tests).
    pub fn with_tick_interval(tick_interval: Duration) -> Self {
        Self { tick_interval }
    }

    fn catalog() -> Vec<MediaSearchResult> {
        let all_formats = vec![
            DownloadFormat::Video1080p,
            DownloadFormat::Video720p,
            DownloadFormat::Video480p,
            DownloadFormat::AudioOpus,
            DownloadFormat::AudioMp3,
        ];

        vec![
            MediaSearchResult {
                media_id: "mh_rust_001".to_string(),
                title: "Rust Systems Architecture: Zero-Allocation Streaming".to_string(),
                channel: "Systems Lab".to_string(),
                duration_secs: 1485,
                estimated_size_bytes: 68_000_000,
                thumbnail_accent: "#0ea5e9".to_string(),
                source_url: "https://youtube.com/watch?v=mh_rust_001".to_string(),
                available_formats: all_formats.clone(),
            },
            MediaSearchResult {
                media_id: "mh_tauri_002".to_string(),
                title: "Tauri v2 Desktop Performance Tuning on Low-Power CPUs".to_string(),
                channel: "Native Desktop Weekly".to_string(),
                duration_secs: 1120,
                estimated_size_bytes: 52_400_000,
                thumbnail_accent: "#14b8a6".to_string(),
                source_url: "https://youtube.com/watch?v=mh_tauri_002".to_string(),
                available_formats: all_formats.clone(),
            },
            MediaSearchResult {
                media_id: "mh_gpui_003".to_string(),
                title: "GPUI Rendering Pipeline & Immediate-Retained Hybrid Views".to_string(),
                channel: "Rust UI Collective".to_string(),
                duration_secs: 1860,
                estimated_size_bytes: 84_200_000,
                thumbnail_accent: "#f59e0b".to_string(),
                source_url: "https://youtube.com/watch?v=mh_gpui_003".to_string(),
                available_formats: all_formats.clone(),
            },
            MediaSearchResult {
                media_id: "mh_audio_004".to_string(),
                title: "Deep Focus Ambient Session — Lossless Opus Mastering".to_string(),
                channel: "Studio Signal".to_string(),
                duration_secs: 2710,
                estimated_size_bytes: 29_500_000,
                thumbnail_accent: "#8b5cf6".to_string(),
                source_url: "https://youtube.com/watch?v=mh_audio_004".to_string(),
                available_formats: all_formats.clone(),
            },
            MediaSearchResult {
                media_id: "mh_codec_005".to_string(),
                title: "H.264 vs VP9 vs AV1 Hardware Decode on Vega 11".to_string(),
                channel: "Hardware Benchmarks".to_string(),
                duration_secs: 940,
                estimated_size_bytes: 41_800_000,
                thumbnail_accent: "#ec4899".to_string(),
                source_url: "https://youtube.com/watch?v=mh_codec_005".to_string(),
                available_formats: all_formats,
            },
        ]
    }
}

#[async_trait]
impl EnginePort for MockEngine {
    fn engine_name(&self) -> &'static str {
        "mock-engine"
    }

    async fn search(
        &self,
        query: &str,
        limit: usize,
        _settings: &AppSettings,
    ) -> Result<Vec<MediaSearchResult>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(LauncherError::EmptyQuery);
        }

        // Small realistic latency to verify async non-blocking UI state.
        tokio::time::sleep(Duration::from_millis(80)).await;

        let needle = trimmed.to_lowercase();
        let catalog = Self::catalog();

        let mut matched: Vec<MediaSearchResult> = catalog
            .iter()
            .filter(|item| {
                item.title.to_lowercase().contains(&needle)
                    || item.channel.to_lowercase().contains(&needle)
                    || item.media_id.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();

        // If the user searches an arbitrary term (including Arabic keywords),
        // synthesize two matching mock items so the full download flow is always testable.
        if matched.is_empty() {
            let safe_slug: String = trimmed
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(10)
                .collect();
            let id_suffix = if safe_slug.is_empty() {
                "custom".to_string()
            } else {
                safe_slug.to_lowercase()
            };

            matched.push(MediaSearchResult {
                media_id: format!("mh_{id_suffix}_1"),
                title: format!("{trimmed} — Full Session (1080p)"),
                channel: "MediaHub Demo Channel".to_string(),
                duration_secs: 920,
                estimated_size_bytes: 46_000_000,
                thumbnail_accent: "#0ea5e9".to_string(),
                source_url: format!("https://youtube.com/watch?v=mh_{id_suffix}_1"),
                available_formats: vec![
                    DownloadFormat::Video1080p,
                    DownloadFormat::Video720p,
                    DownloadFormat::AudioOpus,
                ],
            });
            matched.push(MediaSearchResult {
                media_id: format!("mh_{id_suffix}_2"),
                title: format!("{trimmed} — Compact Audio Extract"),
                channel: "MediaHub Audio Archive".to_string(),
                duration_secs: 615,
                estimated_size_bytes: 18_500_000,
                thumbnail_accent: "#10b981".to_string(),
                source_url: format!("https://youtube.com/watch?v=mh_{id_suffix}_2"),
                available_formats: vec![
                    DownloadFormat::AudioOpus,
                    DownloadFormat::AudioMp3,
                    DownloadFormat::Video480p,
                ],
            });
        }

        matched.truncate(limit.clamp(1, 25));
        Ok(matched)
    }

    async fn download(
        &self,
        request: EngineDownloadRequest,
        progress_tx: mpsc::Sender<EngineProgress>,
        mut signal_rx: watch::Receiver<TransferSignal>,
    ) -> Result<EngineTransferOutcome> {
        let total_bytes = request.estimated_size_bytes.max(4 * 1024 * 1024);
        let mut downloaded = request.start_offset_bytes.min(total_bytes);

        // Simulated throughput scales cleanly with chunk size (weak-PC vs standard).
        let step_bytes = (request.chunk_size_bytes as u64).saturating_mul(6);
        let speed_bps = if request.weak_pc_mode {
            3_600_000
        } else {
            6_400_000
        };

        while downloaded < total_bytes {
            match *signal_rx.borrow() {
                TransferSignal::Pause => {
                    return Ok(EngineTransferOutcome::Paused {
                        bytes_downloaded: downloaded,
                    });
                }
                TransferSignal::Cancel => {
                    return Ok(EngineTransferOutcome::Canceled);
                }
                TransferSignal::Running => {}
            }

            tokio::select! {
                _ = tokio::time::sleep(self.tick_interval) => {
                    downloaded = downloaded.saturating_add(step_bytes).min(total_bytes);
                    let _ = progress_tx
                        .send(EngineProgress {
                            bytes_downloaded: downloaded,
                            total_bytes,
                            speed_bytes_per_sec: speed_bps,
                        })
                        .await;
                }
                changed = signal_rx.changed() => {
                    if changed.is_err() {
                        return Ok(EngineTransferOutcome::Canceled);
                    }
                }
            }
        }

        let safe_name = sanitize_ascii_filename(&request.media_id);
        let filename = format!("{safe_name}.{}", request.format.extension());
        let output_path = PathBuf::from(&request.output_dir)
            .join(filename)
            .to_string_lossy()
            .into_owned();

        Ok(EngineTransferOutcome::Completed(EngineDownloadOutput {
            output_path,
            final_size_bytes: total_bytes,
        }))
    }
}

/// Produces a simple filesystem-safe filename stem for the mock artifact path.
fn sanitize_ascii_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "mediahub_item".to_string()
    } else {
        cleaned
    }
}
