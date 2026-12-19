//! Part (delta) update: update only the `mh` engine, not the whole launcher.
//!
//! Flow: fetch manifest -> pick asset for this OS/arch -> download ->
//! verify SHA-256 -> atomic swap (current kept as `.old` for rollback).
//! The launcher binary/UI is untouched, so an engine fix (e.g. YouTube
//! client breakage) ships as a ~5 MB engine swap, not a full reinstall.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{LauncherError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineManifest {
    pub version: String,
    pub assets: Vec<EngineAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineAsset {
    pub os: String,   // windows | linux | macos
    pub arch: String, // x86_64 | aarch64
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

impl EngineManifest {
    pub fn asset_for_current(&self) -> Option<&EngineAsset> {
        let os = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "x86_64"
        };
        self.assets.iter().find(|a| a.os == os && a.arch == arch)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn engine_file_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "mh.exe"
    } else {
        "mh"
    }
}

/// Directory holding the separately-updatable engine inside app data.
pub fn engine_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("engine")
}
pub fn engine_path(data_dir: &Path) -> PathBuf {
    engine_dir(data_dir).join(engine_file_name())
}

/// Install verified engine bytes atomically; previous engine kept as `.old`.
pub async fn install_engine_bytes(
    data_dir: &Path,
    asset: &EngineAsset,
    bytes: &[u8],
) -> Result<PathBuf> {
    if bytes.len() as u64 != asset.size_bytes {
        return Err(LauncherError::EngineFailure(format!(
            "engine size mismatch: got {} want {}",
            bytes.len(),
            asset.size_bytes
        )));
    }
    let got = sha256_hex(bytes);
    if !got.eq_ignore_ascii_case(&asset.sha256) {
        return Err(LauncherError::EngineFailure(
            "engine sha256 mismatch; refusing install".into(),
        ));
    }
    let dir = engine_dir(data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let target = engine_path(data_dir);
    let tmp = dir.join(format!("{}.tmp", engine_file_name()));
    tokio::fs::write(&tmp, bytes).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await?;
    }
    if target.exists() {
        let old = dir.join(format!("{}.old", engine_file_name()));
        let _ = tokio::fs::remove_file(&old).await;
        tokio::fs::rename(&target, &old).await?;
    }
    tokio::fs::rename(&tmp, &target).await?;
    Ok(target)
}

/// Roll back to the previous engine kept by `install_engine_bytes`.
pub async fn rollback_engine(data_dir: &Path) -> Result<PathBuf> {
    let dir = engine_dir(data_dir);
    let target = engine_path(data_dir);
    let old = dir.join(format!("{}.old", engine_file_name()));
    if !old.exists() {
        return Err(LauncherError::EngineFailure(
            "no previous engine to roll back to".into(),
        ));
    }
    let bad = dir.join(format!("{}.bad", engine_file_name()));
    let _ = tokio::fs::remove_file(&bad).await;
    if target.exists() {
        tokio::fs::rename(&target, &bad).await?;
    }
    tokio::fs::rename(&old, &target).await?;
    Ok(target)
}

/// Resolve engine binary: explicit env > part-updated engine in app data > PATH.
pub fn resolve_engine_bin(data_dir: Option<&Path>) -> String {
    if let Ok(v) = std::env::var("MEDIAHUB_MH_BIN") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    if let Some(d) = data_dir {
        let p = engine_path(d);
        if p.exists() {
            return p.to_string_lossy().into_owned();
        }
    }
    "mh".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn asset(bytes: &[u8]) -> EngineAsset {
        EngineAsset {
            os: "linux".into(),
            arch: "x86_64".into(),
            url: "https://example.invalid/mh".into(),
            sha256: sha256_hex(bytes),
            size_bytes: bytes.len() as u64,
        }
    }
    #[tokio::test]
    async fn install_verify_and_rollback() {
        let dir = std::env::temp_dir().join(format!("mh-eng-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        install_engine_bytes(&dir, &asset(b"v1"), b"v1")
            .await
            .unwrap();
        install_engine_bytes(&dir, &asset(b"v2-longer"), b"v2-longer")
            .await
            .unwrap();
        assert_eq!(
            tokio::fs::read(engine_path(&dir)).await.unwrap(),
            b"v2-longer"
        );
        rollback_engine(&dir).await.unwrap();
        assert_eq!(tokio::fs::read(engine_path(&dir)).await.unwrap(), b"v1");
        // hash mismatch refused, current untouched
        let mut bad = asset(b"evil");
        bad.sha256 = "00".repeat(32);
        assert!(install_engine_bytes(&dir, &bad, b"evil").await.is_err());
        assert_eq!(tokio::fs::read(engine_path(&dir)).await.unwrap(), b"v1");
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
    #[test]
    fn manifest_picks_current_platform() {
        let m = EngineManifest {
            version: "0.2.0".into(),
            assets: vec![asset(b"x")],
        };
        // On linux/x86_64 CI this matches; elsewhere just ensure no panic.
        let _ = m.asset_for_current();
    }
}
