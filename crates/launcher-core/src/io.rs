//! Safe atomic file persistence helpers (zero `unsafe` code).
//!
//! Writes data to a sibling temporary file, calls `sync_all()` to flush OS
//! buffers, and atomically replaces the destination so crashes or power loss
//! never leave half-written JSON or binary files.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::fs;
use tokio::io::AsyncWriteExt;

use crate::error::Result;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Atomically writes `bytes` to `path` via sibling temp file + `sync_all()` + replace.
pub async fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }

    let pid = std::process::id();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    let write_res: Result<()> = async {
        let mut f = fs::File::create(&tmp_path).await?;
        f.write_all(bytes).await?;
        f.sync_all().await?;
        drop(f);
        replace_file(&tmp_path, path).await?;
        Ok(())
    }
    .await;

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path).await;
    }
    write_res
}

/// Atomically writes UTF-8 text to `path`.
pub async fn atomic_write_string(path: &Path, text: &str) -> Result<()> {
    atomic_write_bytes(path, text.as_bytes()).await
}

/// Replaces `dst` with `src`.
///
/// On Unix `rename` atomically replaces an existing destination.
/// On Windows `rename` fails if `dst` already exists, so we move `dst` aside
/// into a unique backup first, move `src` into place, and clean up the backup
/// (restoring `dst` if the second rename fails).
pub async fn replace_file(src: &Path, dst: &Path) -> Result<()> {
    #[cfg(not(windows))]
    {
        fs::rename(src, dst).await?;
        Ok(())
    }

    #[cfg(windows)]
    {
        let pid = std::process::id();
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dst_name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let bak_path = dst.with_file_name(format!(".{dst_name}.bak.{pid}.{seq}"));

        let had_existing = fs::try_exists(dst).await.unwrap_or(false);
        if had_existing {
            fs::rename(dst, &bak_path).await?;
        }
        match fs::rename(src, dst).await {
            Ok(()) => {
                if had_existing {
                    let _ = fs::remove_file(&bak_path).await;
                }
                Ok(())
            }
            Err(err) => {
                if had_existing {
                    let _ = fs::rename(&bak_path, dst).await;
                }
                Err(err.into())
            }
        }
    }
}
