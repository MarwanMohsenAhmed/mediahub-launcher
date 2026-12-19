//! Real adapter: drives external `mh` binary via JSON.
//!
//! Resolution order for the `mh` binary:
//! 1. `MEDIAHUB_MH_BIN` env var
//! 2. Part-updated engine inside `data_dir` (passed via `with_data_dir`, or
//!    `MEDIAHUB_DATA_DIR` env fallback)
//! 3. `mh` on `PATH`

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, watch};

use crate::engine::{
    EngineDownloadOutput, EngineDownloadRequest, EnginePort, EngineProgress, EngineTransferOutcome,
    TransferSignal,
};
use crate::error::{LauncherError, Result};
use crate::models::{AppSettings, DownloadFormat, MediaSearchResult};

/// Maximum stdout payload buffered from `mh --json` (4 MiB).
const MAX_STDOUT_BYTES: usize = 4 * 1024 * 1024;
/// Maximum stderr lines retained for error diagnostics.
const MAX_STDERR_TAIL_LINES: usize = 32;
/// Hard timeout for `mh search` invocations.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Default, Clone)]
pub struct MediaHubAdapter {
    data_dir: Option<PathBuf>,
}

impl MediaHubAdapter {
    /// Creates an adapter using `MEDIAHUB_DATA_DIR` env fallback when resolving `mh`.
    pub fn new() -> Self {
        Self { data_dir: None }
    }

    /// Creates an adapter bound directly to the launcher's app data directory so
    /// part-updated engines inside `<data_dir>/engine/` are always discovered.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        Self {
            data_dir: Some(data_dir),
        }
    }

    fn bin(&self) -> String {
        if let Some(dir) = &self.data_dir {
            return crate::engine_update::resolve_engine_bin(Some(dir.as_path()));
        }
        let env_dir = std::env::var("MEDIAHUB_DATA_DIR").ok().map(PathBuf::from);
        crate::engine_update::resolve_engine_bin(env_dir.as_deref())
    }
}

fn configure_child_process(cmd: &mut Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW (0x08000000) prevents console window flash on Windows.
        cmd.creation_flags(0x0800_0000);
    }

    #[cfg(unix)]
    {
        // Put child in its own process group so cancelling kills grandchild ffmpeg too.
        cmd.process_group(0);
    }
}

/// Terminates `child` and its entire process tree (e.g. grandchild `ffmpeg`)
/// without using `unsafe` code.
async fn terminate_process_tree(child: &mut Child) {
    if let Some(pid) = child.id() {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut tk = Command::new("taskkill");
            tk.args(["/F", "/T", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000);
            let _ = tk.status().await;
        }

        #[cfg(unix)]
        {
            let pgid = format!("-{pid}");
            let _ = Command::new("kill")
                .args(["-TERM", "--", &pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let _ = child.kill().await;
            let _ = Command::new("kill")
                .args(["-KILL", "--", &pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        }
    }

    let _ = child.kill().await;
    let _ = child.wait().await;
}

/// Validates that a media source URL uses `http://` or `https://`.
pub fn validate_media_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(LauncherError::EngineFailure(
            "source_url must not be empty".into(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(LauncherError::EngineFailure(format!(
            "unsupported source_url scheme: only http/https allowed ({trimmed})"
        )));
    }
    Ok(())
}

fn parse_duration(s: &str) -> u64 {
    s.split(':')
        .filter_map(|p| p.trim().parse::<u64>().ok())
        .fold(0, |a, p| a.saturating_mul(60).saturating_add(p))
}

/// Extracts a concise human-readable diagnostic from `mh`'s stderr tail or
/// `FriendlyError` JSON payload.
fn extract_error_detail(stderr_lines: &VecDeque<String>, stdout: &[u8]) -> String {
    // Check if stdout or stderr carried a structured error JSON object.
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(stdout) {
        if let Some(msg) = v
            .get("error")
            .and_then(|e| e.get("message").or(Some(e)))
            .and_then(|m| m.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            return msg.trim().to_string();
        }
    }

    for line in stderr_lines.iter().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(msg) = v
                .get("message")
                .or_else(|| v.get("error").and_then(|e| e.get("message")))
                .and_then(|m| m.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                return msg.trim().to_string();
            }
        }
        // Skip pure progress lines when looking for an error reason.
        if parse_progress(trimmed).is_some() {
            continue;
        }
        return trimmed.to_string();
    }

    "mh download failed".to_string()
}

/// Parses a completed `mh --json download` stdout payload into an [`EngineDownloadOutput`].
/// Enforces the `mh-cli` JSON contract (`status == "succeeded"`, non-empty `path`,
/// and `bytes` / `size_bytes`).
pub fn parse_download_output(stdout: &[u8], fallback_bytes: u64) -> Result<EngineDownloadOutput> {
    let v: serde_json::Value = serde_json::from_slice(stdout)
        .map_err(|e| LauncherError::EngineFailure(format!("mh download invalid json: {e}")))?;

    if let Some(status) = v.get("status").and_then(|s| s.as_str()) {
        if status != "succeeded" {
            let detail = v.get("error").and_then(|e| e.as_str()).unwrap_or(status);
            return Err(LauncherError::EngineFailure(format!(
                "mh download did not succeed ({status}): {detail}"
            )));
        }
    }

    let path = v
        .get("path")
        .and_then(|p| p.as_str())
        .or_else(|| v.get("output_path").and_then(|p| p.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| LauncherError::EngineFailure("mh download json missing output path".into()))?
        .to_string();

    let size = v
        .get("bytes")
        .and_then(|b| b.as_u64())
        .or_else(|| v.get("size_bytes").and_then(|b| b.as_u64()))
        .unwrap_or(fallback_bytes);

    Ok(EngineDownloadOutput {
        output_path: path,
        final_size_bytes: size,
    })
}

async fn read_bounded(
    mut reader: impl tokio::io::AsyncRead + Unpin,
    cap: usize,
) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        let remaining = cap.saturating_sub(buf.len());
        if remaining > 0 {
            let take = n.min(remaining);
            buf.extend_from_slice(&chunk[..take]);
        }
        // Keep draining if child writes more than `cap` so child never blocks on SIGPIPE/full pipe.
    }
    Ok(buf)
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

        let mut cmd = Command::new(self.bin());
        cmd.args([
            "--json",
            "--hl",
            &settings.engine_hl,
            "--gl",
            &settings.engine_gl,
            "search",
            "--limit",
            &limit.to_string(),
            "--",
            query,
        ]);
        configure_child_process(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| LauncherError::EngineFailure(format!("mh spawn: {e}")))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| LauncherError::EngineFailure("no stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| LauncherError::EngineFailure("no stderr".into()))?;

        let stdout_task = tokio::spawn(read_bounded(stdout, MAX_STDOUT_BYTES));
        let stderr_task = tokio::spawn(read_bounded(stderr, 64 * 1024));

        let status = match tokio::time::timeout(SEARCH_TIMEOUT, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(e)) => {
                terminate_process_tree(&mut child).await;
                return Err(LauncherError::EngineFailure(format!("mh wait: {e}")));
            }
            Err(_) => {
                terminate_process_tree(&mut child).await;
                return Err(LauncherError::EngineFailure("mh search timed out".into()));
            }
        };

        let out_bytes = stdout_task
            .await
            .map_err(|e| LauncherError::EngineFailure(format!("stdout task: {e}")))?
            .map_err(|e| LauncherError::EngineFailure(format!("stdout read: {e}")))?;
        let err_bytes = stderr_task
            .await
            .map_err(|e| LauncherError::EngineFailure(format!("stderr task: {e}")))?
            .map_err(|e| LauncherError::EngineFailure(format!("stderr read: {e}")))?;

        if !status.success() {
            let msg = String::from_utf8_lossy(&err_bytes).trim().to_string();
            return Err(LauncherError::EngineFailure(if msg.is_empty() {
                format!("mh search exited with {status}")
            } else {
                msg
            }));
        }

        let v: serde_json::Value = serde_json::from_slice(&out_bytes)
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
        validate_media_url(&req.source_url)?;

        let preset = match req.format {
            DownloadFormat::Video1080p => "1080p",
            DownloadFormat::Video720p => "720p",
            DownloadFormat::Video480p => "480p",
            DownloadFormat::AudioOpus | DownloadFormat::AudioMp3 => "audio",
        };

        let mut cmd = Command::new(self.bin());
        cmd.arg("--json");
        if !req.engine_hl.trim().is_empty() {
            cmd.args(["--hl", req.engine_hl.trim()]);
        }
        if !req.engine_gl.trim().is_empty() {
            cmd.args(["--gl", req.engine_gl.trim()]);
        }
        cmd.args(["download", "-o", &req.output_dir]);
        if req.weak_pc_mode {
            cmd.arg("--weak-pc");
        }
        if matches!(req.format, DownloadFormat::AudioMp3) {
            cmd.args(["--audio-codec", "mp3"]);
        }
        cmd.args(["--", &req.source_url, preset]);
        configure_child_process(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| LauncherError::EngineFailure(format!("mh spawn: {e}")))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| LauncherError::EngineFailure("no stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| LauncherError::EngineFailure("no stderr".into()))?;

        // Drain stdout concurrently to prevent pipe buffer deadlock while reading stderr.
        let stdout_task = tokio::spawn(read_bounded(stdout, MAX_STDOUT_BYTES));

        let mut lines = BufReader::new(stderr).lines();
        let mut stderr_tail: VecDeque<String> = VecDeque::with_capacity(MAX_STDERR_TAIL_LINES);
        let mut last_bytes = req.start_offset_bytes;

        loop {
            tokio::select! {
                line = lines.next_line() => {
                    match line {
                        Ok(Some(l)) => {
                            if let Some(p) = parse_progress(&l) {
                                last_bytes = p.bytes_downloaded;
                                let _ = progress_tx.try_send(p);
                            } else {
                                if stderr_tail.len() >= MAX_STDERR_TAIL_LINES {
                                    stderr_tail.pop_front();
                                }
                                stderr_tail.push_back(l);
                            }
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
                changed = signal_rx.changed() => {
                    if changed.is_err() {
                        terminate_process_tree(&mut child).await;
                        stdout_task.abort();
                        return Ok(EngineTransferOutcome::Canceled);
                    }
                    let sig = *signal_rx.borrow();
                    match sig {
                        TransferSignal::Pause => {
                            terminate_process_tree(&mut child).await;
                            stdout_task.abort();
                            return Ok(EngineTransferOutcome::Paused { bytes_downloaded: last_bytes });
                        }
                        TransferSignal::Cancel => {
                            terminate_process_tree(&mut child).await;
                            stdout_task.abort();
                            return Ok(EngineTransferOutcome::Canceled);
                        }
                        TransferSignal::Running => {}
                    }
                }
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
        let stdout_bytes = stdout_task
            .await
            .map_err(|e| LauncherError::EngineFailure(format!("stdout task: {e}")))?
            .map_err(|e| LauncherError::EngineFailure(format!("stdout read: {e}")))?;

        if !status.success() {
            return Err(LauncherError::EngineFailure(extract_error_detail(
                &stderr_tail,
                &stdout_bytes,
            )));
        }

        let output = parse_download_output(&stdout_bytes, last_bytes)?;
        Ok(EngineTransferOutcome::Completed(output))
    }
}

/// Safely parses an `mh` progress line like `[====] 42.0% (12.5/30.0 MiB) @ 3.2 MiB/s`.
/// Uses checked slicing so malformed stderr lines can never panic.
pub fn parse_progress(l: &str) -> Option<EngineProgress> {
    let open = l.find('(')?;
    let rest = l.get(open + 1..)?;
    let (unit_pos, multiplier) = if let Some(pos) = rest.find(" MiB)") {
        (pos, 1_048_576.0_f64)
    } else if let Some(pos) = rest.find(" KiB)") {
        (pos, 1024.0_f64)
    } else {
        let pos = rest.find(" GiB)")?;
        (pos, 1_073_741_824.0_f64)
    };

    let inner = rest.get(..unit_pos)?;
    let (done_str, total_str) = inner.split_once('/')?;
    let done: f64 = done_str.trim().parse().ok()?;
    let total: f64 = total_str.trim().parse().ok()?;
    if !done.is_finite() || !total.is_finite() || done < 0.0 || total < 0.0 {
        return None;
    }

    let speed = l
        .split("@ ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0);

    Some(EngineProgress {
        bytes_downloaded: (done * multiplier) as u64,
        total_bytes: (total * multiplier) as u64,
        speed_bytes_per_sec: (speed * 1_048_576.0) as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_progress_handles_reversed_delimiters_without_panicking() {
        // Previously panicked with slice index start > end when " MiB)" preceded "(".
        assert!(parse_progress("weird 5.0 MiB) before (1/2").is_none());
        assert!(parse_progress("").is_none());
        assert!(parse_progress("(NaN/10 MiB)").is_none());
        assert!(parse_progress("(-1/10 MiB)").is_none());
    }

    #[test]
    fn parse_progress_parses_valid_mib_and_kib_lines() {
        let p = parse_progress("[####] 50.0% (10.0/20.0 MiB) @ 2.5 MiB/s");
        assert!(p.is_some());
        if let Some(p) = p {
            assert_eq!(p.bytes_downloaded, 10 * 1_048_576);
            assert_eq!(p.total_bytes, 20 * 1_048_576);
            assert_eq!(p.speed_bytes_per_sec, (2.5 * 1_048_576.0) as u64);
        }

        let k = parse_progress("(512/1024 KiB) @ 1.0 MiB/s");
        assert!(k.is_some());
        if let Some(k) = k {
            assert_eq!(k.bytes_downloaded, 512 * 1024);
            assert_eq!(k.total_bytes, 1024 * 1024);
        }
    }

    #[test]
    fn parse_download_output_reads_bytes_and_checks_status() {
        let ok_json = br#"{"status":"succeeded","path":"/tmp/video.mp4","bytes":123456}"#;
        let out = parse_download_output(ok_json, 0);
        assert!(out.is_ok());
        if let Ok(out) = out {
            assert_eq!(out.output_path, "/tmp/video.mp4");
            assert_eq!(out.final_size_bytes, 123456);
        }

        let failed_json = br#"{"status":"failed","error":"403 forbidden","path":""}"#;
        assert!(parse_download_output(failed_json, 0).is_err());

        let missing_path = br#"{"status":"succeeded","bytes":100}"#;
        assert!(parse_download_output(missing_path, 0).is_err());
    }

    #[test]
    fn validate_media_url_rejects_non_http_schemes() {
        assert!(validate_media_url("https://www.youtube.com/watch?v=abc").is_ok());
        assert!(validate_media_url("http://example.com/v.mp4").is_ok());
        assert!(validate_media_url("file:///etc/passwd").is_err());
        assert!(validate_media_url("--evil-flag").is_err());
        assert!(validate_media_url("").is_err());
    }
}
