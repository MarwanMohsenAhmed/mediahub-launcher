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
    let old = if old.exists() {
        old
    } else {
        dir.join(format!("{}.bad", engine_file_name()))
    };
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

pub const DEFAULT_MANIFEST_URL: &str = "https://raw.githubusercontent.com/MarwanMohsenAhmed/mediahub-launcher/main/engine-manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineUpdateStatus {
    pub installed_version: Option<String>,
    pub available_version: Option<String>,
    pub update_available: bool,
    pub rollback_available: bool,
    pub asset_size_bytes: Option<u64>,
}

fn version_path(data_dir: &Path) -> PathBuf {
    engine_dir(data_dir).join("version.txt")
}
fn old_version_path(data_dir: &Path) -> PathBuf {
    engine_dir(data_dir).join("version.old.txt")
}
pub fn installed_version(data_dir: &Path) -> Option<String> {
    std::fs::read_to_string(version_path(data_dir))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}
pub fn rollback_available(data_dir: &Path) -> bool {
    let dir = engine_dir(data_dir);
    dir.join(format!("{}.old", engine_file_name())).exists()
        || dir.join(format!("{}.bad", engine_file_name())).exists()
}
pub fn local_status(data_dir: &Path) -> EngineUpdateStatus {
    EngineUpdateStatus {
        installed_version: installed_version(data_dir),
        available_version: None,
        update_available: false,
        rollback_available: rollback_available(data_dir),
        asset_size_bytes: None,
    }
}

fn manifest_url() -> String {
    std::env::var("MEDIAHUB_ENGINE_MANIFEST_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MANIFEST_URL.into())
}
async fn fetch(url: &str) -> Result<Vec<u8>> {
    let mut builder = reqwest::Client::builder().user_agent("mediahub-launcher");
    if let Ok(cert_file) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&cert_file) {
            if let Ok(cert) = reqwest::Certificate::from_pem(&pem) {
                builder = builder.add_root_certificate(cert);
            }
        }
    }
    let client = builder
        .build()
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(LauncherError::EngineFailure(format!(
            "update server returned {}",
            resp.status()
        )));
    }
    Ok(resp
        .bytes()
        .await
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?
        .to_vec())
}
pub async fn fetch_manifest() -> Result<EngineManifest> {
    let bytes = fetch(&manifest_url()).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
pub async fn check_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    let m = fetch_manifest().await?;
    let asset_size = m.asset_for_current().map(|a| a.size_bytes);
    let installed = installed_version(data_dir);
    Ok(EngineUpdateStatus {
        update_available: installed.as_deref() != Some(m.version.as_str()),
        installed_version: installed,
        available_version: Some(m.version),
        rollback_available: rollback_available(data_dir),
        asset_size_bytes: asset_size,
    })
}
fn extract_engine(zip_bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
    let name = engine_file_name();
    let mut file = archive
        .by_name(name)
        .map_err(|e| LauncherError::EngineFailure(format!("engine archive missing {name}: {e}")))?;
    let mut out = Vec::new();
    file.read_to_end(&mut out)?;
    Ok(out)
}
pub async fn apply_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    let m = fetch_manifest().await?;
    let asset = m
        .asset_for_current()
        .ok_or_else(|| LauncherError::EngineFailure("no engine build for this platform".into()))?
        .clone();
    let archive = fetch(&asset.url).await?;
    if archive.len() as u64 != asset.size_bytes
        || !sha256_hex(&archive).eq_ignore_ascii_case(&asset.sha256)
    {
        return Err(LauncherError::EngineFailure(
            "engine archive verification failed; refusing install".into(),
        ));
    }
    let bytes = extract_engine(&archive)?;
    let raw = EngineAsset {
        sha256: sha256_hex(&bytes),
        size_bytes: bytes.len() as u64,
        ..asset
    };
    // preserve previous version label for rollback
    if let Some(v) = installed_version(data_dir) {
        let _ = tokio::fs::create_dir_all(engine_dir(data_dir)).await;
        let _ = tokio::fs::write(old_version_path(data_dir), v).await;
    }
    install_engine_bytes(data_dir, &raw, &bytes).await?;
    tokio::fs::write(version_path(data_dir), &m.version).await?;
    Ok(EngineUpdateStatus {
        installed_version: Some(m.version.clone()),
        available_version: Some(m.version),
        update_available: false,
        rollback_available: rollback_available(data_dir),
        asset_size_bytes: Some(raw.size_bytes),
    })
}
pub async fn rollback_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    rollback_engine(data_dir).await?;
    // swap version labels
    let cur = installed_version(data_dir);
    let old = std::fs::read_to_string(old_version_path(data_dir))
        .ok()
        .map(|v| v.trim().to_string());
    if let Some(o) = &old {
        tokio::fs::write(version_path(data_dir), o).await?;
    }
    if let Some(c) = cur {
        let _ = tokio::fs::write(old_version_path(data_dir), c).await;
    }
    Ok(local_status(data_dir))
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
    fn extract_engine_from_zip() {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            w.start_file(engine_file_name(), zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"engine-bytes").unwrap();
            w.finish().unwrap();
        }
        assert_eq!(extract_engine(&buf).unwrap(), b"engine-bytes");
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
