//! Real adapter: drives external `mh` binary via JSON. Path: MEDIAHUB_MH_BIN or `mh`.
use crate::engine::{
    EngineDownloadOutput, EngineDownloadRequest, EnginePort, EngineProgress, EngineTransferOutcome,
    TransferSignal,
};
use crate::error::{LauncherError, Result};
use crate::models::{AppSettings, DownloadFormat, MediaSearchResult};
use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};
#[derive(Debug, Default)]
pub struct MediaHubAdapter;
impl MediaHubAdapter {
    pub fn new() -> Self {
        Self
    }
    fn bin() -> String {
        let data = std::env::var("MEDIAHUB_DATA_DIR")
            .ok()
            .map(std::path::PathBuf::from);
        crate::engine_update::resolve_engine_bin(data.as_deref())
    }
}
fn parse_duration(s: &str) -> u64 {
    s.split(':')
        .filter_map(|p| p.parse::<u64>().ok())
        .fold(0, |a, p| a * 60 + p)
}
#[async_trait]
impl EnginePort for MediaHubAdapter {
    fn engine_name(&self) -> &'static str {
        "mediahub-rs (mh binary)"
    }
    async fn search(
        &self,
        query: &str,
        limit: usize,
        settings: &AppSettings,
    ) -> Result<Vec<MediaSearchResult>> {
        if query.trim().is_empty() {
            return Err(LauncherError::EmptyQuery);
        }
        let out = Command::new(Self::bin())
            .args([
                "--json",
                "search",
                query,
                "--limit",
                &limit.to_string(),
                "--hl",
                &settings.engine_hl,
                "--gl",
                &settings.engine_gl,
            ])
            .output()
            .await
            .map_err(|e| LauncherError::EngineFailure(format!("mh spawn: {e}")))?;
        if !out.status.success() {
            return Err(LauncherError::EngineFailure(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        let v: serde_json::Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| LauncherError::EngineFailure(format!("mh json: {e}")))?;
        let items = v
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .map(|it| MediaSearchResult {
                media_id: it["id"].as_str().unwrap_or_default().into(),
                title: it["title"].as_str().unwrap_or_default().into(),
                channel: it["channel_name"].as_str().unwrap_or_default().into(),
                duration_secs: parse_duration(it["duration_text"].as_str().unwrap_or("")),
                estimated_size_bytes: 0,
                thumbnail_accent: it["thumbnails"][0]["url"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
                source_url: it["url"].as_str().unwrap_or_default().into(),
                available_formats: vec![
                    DownloadFormat::Video1080p,
                    DownloadFormat::Video720p,
                    DownloadFormat::Video480p,
                    DownloadFormat::AudioOpus,
                    DownloadFormat::AudioMp3,
                ],
            })
            .collect())
    }
    async fn download(
        &self,
        req: EngineDownloadRequest,
        progress_tx: mpsc::Sender<EngineProgress>,
        mut signal_rx: watch::Receiver<TransferSignal>,
    ) -> Result<EngineTransferOutcome> {
        let preset = match req.format {
            DownloadFormat::Video1080p => "1080p",
            DownloadFormat::Video720p => "720p",
            DownloadFormat::Video480p => "480p",
            DownloadFormat::AudioOpus | DownloadFormat::AudioMp3 => "audio",
        };
        let mut cmd = Command::new(Self::bin());
        cmd.args([
            "--json",
            "download",
            &req.source_url,
            preset,
            "-o",
            &req.output_dir,
        ]);
        if req.weak_pc_mode {
            cmd.arg("--weak-pc");
        }
        if matches!(req.format, DownloadFormat::AudioMp3) {
            cmd.args(["--audio-codec", "mp3"]);
        }
        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| LauncherError::EngineFailure(format!("mh spawn: {e}")))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| LauncherError::EngineFailure("no stderr".into()))?;
        let mut lines = BufReader::new(stderr).lines();
        let mut last_bytes = req.start_offset_bytes;
        loop {
            tokio::select! {
                line = lines.next_line() => { match line { Ok(Some(l)) => { if let Some(p) = parse_progress(&l) { last_bytes = p.bytes_downloaded; let _ = progress_tx.try_send(p); } } _ => break, } }
                _ = signal_rx.changed() => { let sig = *signal_rx.borrow(); match sig {
                    TransferSignal::Pause => { let _ = child.kill().await; return Ok(EngineTransferOutcome::Paused { bytes_downloaded: last_bytes }); }
                    TransferSignal::Cancel => { let _ = child.kill().await; return Ok(EngineTransferOutcome::Canceled); }
                    TransferSignal::Running => {}
                } }
            }
        }
        let out = child
            .wait_with_output()
            .await
            .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
        if !out.status.success() {
            return Err(LauncherError::EngineFailure("mh download failed".into()));
        }
        let v: serde_json::Value =
            serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
        let path = v["path"]
            .as_str()
            .or_else(|| v["output_path"].as_str())
            .unwrap_or_default()
            .to_string();
        let size = v["size_bytes"].as_u64().unwrap_or(last_bytes);
        Ok(EngineTransferOutcome::Completed(EngineDownloadOutput {
            output_path: path,
            final_size_bytes: size,
        }))
    }
}
fn parse_progress(l: &str) -> Option<EngineProgress> {
    let open = l.find('(')?;
    let close = l.find(" MiB)")?;
    let (done, total) = l[open + 1..close].split_once('/')?;
    let done: f64 = done.trim().parse().ok()?;
    let total: f64 = total.trim().parse().ok()?;
    let speed = l
        .split("@ ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    Some(EngineProgress {
        bytes_downloaded: (done * 1_048_576.0) as u64,
        total_bytes: (total * 1_048_576.0) as u64,
        speed_bytes_per_sec: (speed * 1_048_576.0) as u64,
    })
}
