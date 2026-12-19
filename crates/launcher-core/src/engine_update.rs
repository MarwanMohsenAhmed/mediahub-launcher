//! Part (delta) update: update only the `mh` engine, not the whole launcher.
//!
//! Flow: fetch manifest over HTTPS -> verify Ed25519 manifest signature ->
//! enforce SemVer no-downgrade & `min_launcher_version` -> stream asset to disk
//! with size cap + SHA-256 -> bounded zip extraction -> atomic swap (previous
//! kept as `.old` for rollback) -> atomic `version.txt` update AFTER swap.
//!
//! Preserves `SSL_CERT_FILE` custom root certificate support.

use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::error::{LauncherError, Result};
use crate::io::{atomic_write_string, replace_file};

/// Maximum allowed engine archive or extracted binary size (64 MiB).
const MAX_ENGINE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum manifest JSON size (1 MiB).
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// Pinned Ed25519 public key (base64, 32 bytes) used to verify `engine-manifest.json`.
///
/// NOTE FOR RELEASE OPS: Replace this placeholder with the real 32-byte Ed25519
/// public key corresponding to the GitHub Actions release signing private key.
/// In debug/test builds only, `MEDIAHUB_UPDATE_PUBKEY` (base64) can override it.
pub const PINNED_MANIFEST_PUBKEY_B64: &str = "sXrAma4gX5Z/2491VhfRWN8yQgV9zYa+OB82hwEw2AQ=";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub version: String,
    #[serde(default)]
    pub min_launcher_version: Option<String>,
    pub assets: Vec<EngineAsset>,
    /// Base64-encoded Ed25519 signature over [`EngineManifest::canonical_signing_payload`].
    #[serde(default)]
    pub signature: Option<String>,
}

fn default_schema_version() -> u32 {
    1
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

    /// Deterministic canonical byte representation signed by Ed25519 so JSON
    /// formatting or key ordering never invalidates signatures.
    pub fn canonical_signing_payload(&self) -> Vec<u8> {
        let mut sorted_assets = self.assets.clone();
        sorted_assets.sort_by(|a, b| {
            (&a.os, &a.arch, &a.url, &a.sha256, a.size_bytes).cmp(&(
                &b.os,
                &b.arch,
                &b.url,
                &b.sha256,
                b.size_bytes,
            ))
        });

        let mut out = format!(
            "mediahub-engine-manifest-v{}\nversion={}\nmin_launcher_version={}\n",
            self.schema_version,
            self.version.trim(),
            self.min_launcher_version.as_deref().unwrap_or("")
        );
        for a in &sorted_assets {
            out.push_str(&format!(
                "asset={}|{}|{}|{}|{}\n",
                a.os,
                a.arch,
                a.url,
                a.sha256.to_ascii_lowercase(),
                a.size_bytes
            ));
        }
        out.into_bytes()
    }
}

/// Verifies the Ed25519 signature on `manifest` against the pinned public key
/// (in debug/test builds, `MEDIAHUB_UPDATE_PUBKEY` can override it).
pub fn verify_manifest_signature(manifest: &EngineManifest) -> Result<()> {
    #[cfg(any(test, debug_assertions))]
    let pubkey_b64 = std::env::var("MEDIAHUB_UPDATE_PUBKEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| PINNED_MANIFEST_PUBKEY_B64.to_string());
    #[cfg(not(any(test, debug_assertions)))]
    let pubkey_b64 = PINNED_MANIFEST_PUBKEY_B64;

    let pubkey_bytes = base64::engine::general_purpose::STANDARD
        .decode(pubkey_b64.trim())
        .map_err(|_| LauncherError::EngineFailure("invalid update public key encoding".into()))?;
    if pubkey_bytes.len() != 32 {
        return Err(LauncherError::EngineFailure(
            "invalid update public key length".into(),
        ));
    }

    let sig_b64 = manifest
        .signature
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            LauncherError::EngineFailure(
                "engine manifest is unsigned; refusing unverified update".into(),
            )
        })?;

    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64)
        .map_err(|_| LauncherError::EngineFailure("invalid manifest signature encoding".into()))?;

    let payload = manifest.canonical_signing_payload();
    let key = UnparsedPublicKey::new(&ED25519, &pubkey_bytes);
    key.verify(&payload, &sig_bytes).map_err(|_| {
        LauncherError::EngineFailure(
            "engine manifest Ed25519 signature verification failed; refusing update".into(),
        )
    })
}

/// Validates that an update URL uses HTTPS (in debug/test builds, localhost HTTP
/// is permitted only when `MEDIAHUB_ALLOW_INSECURE_UPDATE_URL=1` is set).
pub fn validate_update_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") {
        return Ok(());
    }
    #[cfg(any(test, debug_assertions))]
    {
        let allow_local = std::env::var("MEDIAHUB_ALLOW_INSECURE_UPDATE_URL")
            .map(|v| v == "1")
            .unwrap_or(false);
        if allow_local
            && (trimmed.starts_with("http://127.0.0.1") || trimmed.starts_with("http://localhost"))
        {
            return Ok(());
        }
    }
    Err(LauncherError::EngineFailure(format!(
        "update URL must use https:// ({trimmed})"
    )))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<String>,
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let s = s.split('+').next()?;
    let (core, pre_opt) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre = pre_opt
        .map(|p| p.split('.').map(ToString::to_string).collect())
        .unwrap_or_default();
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

fn cmp_semver(a: &SemVer, b: &SemVer) -> Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| match (a.pre.is_empty(), b.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // release > prerelease
            (false, true) => Ordering::Less,
            (false, false) => {
                for (ai, bi) in a.pre.iter().zip(b.pre.iter()) {
                    let ord = match (ai.parse::<u64>(), bi.parse::<u64>()) {
                        (Ok(an), Ok(bn)) => an.cmp(&bn),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => ai.cmp(bi),
                    };
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                a.pre.len().cmp(&b.pre.len())
            }
        })
}

/// Returns `true` strictly when `candidate` is a valid SemVer newer than `installed`.
/// If `installed` is `None`, any valid SemVer `candidate` is considered newer.
pub fn is_newer_version(installed: Option<&str>, candidate: &str) -> bool {
    let Some(cand) = parse_semver(candidate) else {
        return false;
    };
    match installed {
        None => true,
        Some(cur) => match parse_semver(cur) {
            Some(cur_sv) => cmp_semver(&cand, &cur_sv) == Ordering::Greater,
            None => false,
        },
    }
}

fn check_min_launcher_version(min_required: Option<&str>) -> Result<()> {
    let Some(min_str) = min_required.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let Some(min_sv) = parse_semver(min_str) else {
        return Err(LauncherError::EngineFailure(format!(
            "invalid min_launcher_version in manifest: {min_str}"
        )));
    };
    let Some(cur_sv) = parse_semver(env!("CARGO_PKG_VERSION")) else {
        return Ok(());
    };
    if cmp_semver(&cur_sv, &min_sv) == Ordering::Less {
        return Err(LauncherError::EngineFailure(format!(
            "engine update requires launcher >= {min_str} (current: {})",
            env!("CARGO_PKG_VERSION")
        )));
    }
    Ok(())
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
    if bytes.len() as u64 > MAX_ENGINE_BYTES {
        return Err(LauncherError::EngineFailure(format!(
            "engine binary exceeds maximum allowed size ({MAX_ENGINE_BYTES} bytes)"
        )));
    }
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

    {
        let mut f = tokio::fs::File::create(&tmp).await?;
        f.write_all(bytes).await?;
        f.sync_all().await?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await?;
    }

    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        let old = dir.join(format!("{}.old", engine_file_name()));
        replace_file(&target, &old).await?;
    }
    replace_file(&tmp, &target).await?;
    Ok(target)
}

/// Roll back to the previous engine kept by `install_engine_bytes`.
pub async fn rollback_engine(data_dir: &Path) -> Result<PathBuf> {
    let dir = engine_dir(data_dir);
    let target = engine_path(data_dir);
    let old_primary = dir.join(format!("{}.old", engine_file_name()));
    let old_bad = dir.join(format!("{}.bad", engine_file_name()));

    let old = if tokio::fs::try_exists(&old_primary).await.unwrap_or(false) {
        old_primary
    } else if tokio::fs::try_exists(&old_bad).await.unwrap_or(false) {
        old_bad
    } else {
        return Err(LauncherError::EngineFailure(
            "no previous engine to roll back to".into(),
        ));
    };

    let bad = dir.join(format!("{}.bad", engine_file_name()));
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        replace_file(&target, &bad).await?;
    }
    replace_file(&old, &target).await?;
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

pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/MarwanMohsenAhmed/mediahub-launcher/main/engine-manifest.json";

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

async fn installed_version_async(data_dir: &Path) -> Option<String> {
    tokio::fs::read_to_string(version_path(data_dir))
        .await
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn rollback_available(data_dir: &Path) -> bool {
    let dir = engine_dir(data_dir);
    dir.join(format!("{}.old", engine_file_name())).exists()
        || dir.join(format!("{}.bad", engine_file_name())).exists()
}

async fn rollback_available_async(data_dir: &Path) -> bool {
    let dir = engine_dir(data_dir);
    tokio::fs::try_exists(dir.join(format!("{}.old", engine_file_name())))
        .await
        .unwrap_or(false)
        || tokio::fs::try_exists(dir.join(format!("{}.bad", engine_file_name())))
            .await
            .unwrap_or(false)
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
    #[cfg(any(test, debug_assertions))]
    {
        if let Some(url) = std::env::var("MEDIAHUB_ENGINE_MANIFEST_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
        {
            return url;
        }
    }
    DEFAULT_MANIFEST_URL.into()
}

/// Returns a pooled `reqwest::Client` configured with timeouts and `SSL_CERT_FILE`
/// support. Rebuilds automatically if `SSL_CERT_FILE` changes.
fn http_client() -> Result<reqwest::Client> {
    type ClientPool = OnceLock<Mutex<Option<(Option<String>, reqwest::Client)>>>;
    static POOL: ClientPool = OnceLock::new();
    let current_cert = std::env::var("SSL_CERT_FILE").ok();
    let mutex = POOL.get_or_init(|| Mutex::new(None));

    if let Ok(guard) = mutex.lock() {
        if let Some((cached_cert, client)) = guard.as_ref() {
            if cached_cert == &current_cert {
                return Ok(client.clone());
            }
        }
    }

    let mut builder = reqwest::Client::builder()
        .user_agent("mediahub-launcher")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::limited(5));

    // Preserve SSL_CERT_FILE custom root certificate handling.
    if let Some(ref cert_file) = current_cert {
        if let Ok(pem) = std::fs::read(cert_file) {
            if let Ok(cert) = reqwest::Certificate::from_pem(&pem) {
                builder = builder.add_root_certificate(cert);
            }
        }
    }

    let client = builder
        .build()
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;

    if let Ok(mut guard) = mutex.lock() {
        *guard = Some((current_cert, client.clone()));
    }
    Ok(client)
}

async fn fetch_bounded(url: &str, max_bytes: u64) -> Result<Vec<u8>> {
    validate_update_url(url)?;
    let client = http_client()?;
    let mut resp = client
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
    if let Some(len) = resp.content_length() {
        if len > max_bytes {
            return Err(LauncherError::EngineFailure(format!(
                "update payload too large: {len} bytes (limit {max_bytes})"
            )));
        }
    }

    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?
    {
        if (buf.len() as u64).saturating_add(chunk.len() as u64) > max_bytes {
            return Err(LauncherError::EngineFailure(format!(
                "update payload exceeded size limit ({max_bytes} bytes)"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Streams an engine archive directly to a temp file while computing SHA-256
/// and enforcing `MAX_ENGINE_BYTES`.
async fn download_and_verify_archive(
    url: &str,
    expected_size: u64,
    expected_sha256: &str,
    tmp_path: &Path,
) -> Result<()> {
    validate_update_url(url)?;
    if expected_size > MAX_ENGINE_BYTES {
        return Err(LauncherError::EngineFailure(format!(
            "engine archive exceeds maximum size ({MAX_ENGINE_BYTES} bytes)"
        )));
    }

    let client = http_client()?;
    let mut resp = client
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

    let mut file = tokio::fs::File::create(tmp_path).await?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?
    {
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_ENGINE_BYTES {
            drop(file);
            let _ = tokio::fs::remove_file(tmp_path).await;
            return Err(LauncherError::EngineFailure(
                "engine archive exceeded size cap during download".into(),
            ));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.sync_all().await?;
    drop(file);

    let got_hash: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if total != expected_size || !got_hash.eq_ignore_ascii_case(expected_sha256) {
        let _ = tokio::fs::remove_file(tmp_path).await;
        return Err(LauncherError::EngineFailure(
            "engine archive verification failed; refusing install".into(),
        ));
    }
    Ok(())
}

pub async fn fetch_manifest() -> Result<EngineManifest> {
    let url = manifest_url();
    let bytes = fetch_bounded(&url, MAX_MANIFEST_BYTES).await?;
    let manifest: EngineManifest = serde_json::from_slice(&bytes)?;
    verify_manifest_signature(&manifest)?;
    check_min_launcher_version(manifest.min_launcher_version.as_deref())?;
    Ok(manifest)
}

pub async fn check_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    let m = fetch_manifest().await?;
    let asset_size = m.asset_for_current().map(|a| a.size_bytes);
    let installed = installed_version_async(data_dir).await;
    let update_available = is_newer_version(installed.as_deref(), &m.version);
    Ok(EngineUpdateStatus {
        update_available,
        installed_version: installed,
        available_version: Some(m.version),
        rollback_available: rollback_available_async(data_dir).await,
        asset_size_bytes: asset_size,
    })
}

/// Extracts `mh` / `mh.exe` from a zip archive with a strict decompression cap
/// (defending against zip bombs) and matching by basename even in subdirectories.
pub fn extract_engine_from_reader<R: Read + std::io::Seek>(reader: R) -> Result<Vec<u8>> {
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
    let want_name = engine_file_name();

    let mut matched_index = None;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let enclosed = entry.enclosed_name();
        let basename = enclosed
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str());
        if basename == Some(want_name) {
            matched_index = Some(i);
            break;
        }
    }

    let idx = matched_index.ok_or_else(|| {
        LauncherError::EngineFailure(format!("engine archive missing {want_name}"))
    })?;

    let file = archive
        .by_index(idx)
        .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;

    let mut out = Vec::new();
    file.take(MAX_ENGINE_BYTES + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_ENGINE_BYTES {
        return Err(LauncherError::EngineFailure(format!(
            "extracted engine exceeds {MAX_ENGINE_BYTES}-byte safety limit"
        )));
    }
    Ok(out)
}

pub async fn apply_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    let m = fetch_manifest().await?;
    let prev_version = installed_version_async(data_dir).await;

    if !is_newer_version(prev_version.as_deref(), &m.version) {
        return Err(LauncherError::EngineFailure(format!(
            "manifest version {} is not newer than installed {:?}",
            m.version, prev_version
        )));
    }

    let asset = m
        .asset_for_current()
        .ok_or_else(|| LauncherError::EngineFailure("no engine build for this platform".into()))?
        .clone();

    let dir = engine_dir(data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let archive_tmp = dir.join(format!("archive.{}.zip.tmp", std::process::id()));

    download_and_verify_archive(&asset.url, asset.size_bytes, &asset.sha256, &archive_tmp).await?;

    let archive_path_for_extract = archive_tmp.clone();
    let extract_res = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let f = std::fs::File::open(&archive_path_for_extract)?;
        extract_engine_from_reader(f)
    })
    .await
    .map_err(|e| LauncherError::EngineFailure(format!("extract task: {e}")))?;

    let _ = tokio::fs::remove_file(&archive_tmp).await;
    let bytes = extract_res?;

    let raw = EngineAsset {
        sha256: sha256_hex(&bytes),
        size_bytes: bytes.len() as u64,
        ..asset
    };

    install_engine_bytes(data_dir, &raw, &bytes).await?;

    // Only update version metadata AFTER the binary swap has succeeded.
    if let Some(prev) = prev_version {
        atomic_write_string(&old_version_path(data_dir), &prev).await?;
    }
    atomic_write_string(&version_path(data_dir), &m.version).await?;

    Ok(EngineUpdateStatus {
        installed_version: Some(m.version.clone()),
        available_version: Some(m.version),
        update_available: false,
        rollback_available: rollback_available_async(data_dir).await,
        asset_size_bytes: Some(raw.size_bytes),
    })
}

pub async fn rollback_engine_update(data_dir: &Path) -> Result<EngineUpdateStatus> {
    rollback_engine(data_dir).await?;

    let cur = installed_version_async(data_dir).await;
    let old = tokio::fs::read_to_string(old_version_path(data_dir))
        .await
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());

    match old {
        Some(o) => {
            atomic_write_string(&version_path(data_dir), &o).await?;
        }
        None => {
            // Do not leave stale newer version label when previous version is unknown.
            let _ = tokio::fs::remove_file(version_path(data_dir)).await;
        }
    }
    if let Some(c) = cur {
        let _ = atomic_write_string(&old_version_path(data_dir), &c).await;
    }

    Ok(EngineUpdateStatus {
        installed_version: installed_version_async(data_dir).await,
        available_version: None,
        update_available: false,
        rollback_available: rollback_available_async(data_dir).await,
        asset_size_bytes: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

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
    async fn install_verify_and_rollback() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mh-eng-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        install_engine_bytes(&dir, &asset(b"v1"), b"v1").await?;
        install_engine_bytes(&dir, &asset(b"v2-longer"), b"v2-longer").await?;
        assert_eq!(tokio::fs::read(engine_path(&dir)).await?, b"v2-longer");
        rollback_engine(&dir).await?;
        assert_eq!(tokio::fs::read(engine_path(&dir)).await?, b"v1");

        // Hash mismatch refused, current untouched.
        let mut bad = asset(b"evil");
        bad.sha256 = "00".repeat(32);
        assert!(install_engine_bytes(&dir, &bad, b"evil").await.is_err());
        assert_eq!(tokio::fs::read(engine_path(&dir)).await?, b"v1");

        let _ = tokio::fs::remove_dir_all(&dir).await;
        Ok(())
    }

    #[test]
    fn extract_engine_from_nested_zip_path() -> Result<()> {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let nested = format!("mediahub-v0.2.0/{}", engine_file_name());
            w.start_file(nested, zip::write::SimpleFileOptions::default())
                .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
            w.write_all(b"engine-bytes")?;
            w.finish()
                .map_err(|e| LauncherError::EngineFailure(e.to_string()))?;
        }
        assert_eq!(
            extract_engine_from_reader(std::io::Cursor::new(&buf))?,
            b"engine-bytes"
        );
        Ok(())
    }

    #[test]
    fn semver_comparison_prevents_downgrades() {
        assert!(is_newer_version(None, "0.2.0-beta.1"));
        assert!(is_newer_version(Some("0.2.0-beta.1"), "0.2.0-beta.2"));
        assert!(is_newer_version(Some("0.2.0-beta.2"), "0.2.0"));
        assert!(!is_newer_version(Some("0.2.0"), "0.2.0-beta.2"));
        assert!(!is_newer_version(Some("0.2.0"), "0.1.9"));
        assert!(!is_newer_version(Some("0.2.0"), "0.2.0"));
        assert!(!is_newer_version(Some("0.2.0"), "not-a-version"));
    }

    #[test]
    fn ed25519_manifest_signature_verification() -> Result<()> {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| LauncherError::EngineFailure("keygen".into()))?;
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
            .map_err(|_| LauncherError::EngineFailure("keypair".into()))?;
        let pub_b64 = base64::engine::general_purpose::STANDARD.encode(pair.public_key().as_ref());

        let mut manifest = EngineManifest {
            schema_version: 2,
            version: "0.2.1".into(),
            min_launcher_version: Some("0.1.0".into()),
            assets: vec![asset(b"bin")],
            signature: None,
        };

        // Unsigned manifest must fail.
        let payload = manifest.canonical_signing_payload();
        let sig = pair.sign(&payload);
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.as_ref());

        // Verify directly using ring with the generated keypair.
        let pub_bytes = base64::engine::general_purpose::STANDARD
            .decode(&pub_b64)
            .map_err(|_| LauncherError::EngineFailure("b64".into()))?;
        let key = UnparsedPublicKey::new(&ED25519, &pub_bytes);
        let sig_bytes = base64::engine::general_purpose::STANDARD
            .decode(&sig_b64)
            .map_err(|_| LauncherError::EngineFailure("b64".into()))?;
        assert!(key.verify(&payload, &sig_bytes).is_ok());

        // Tampering with asset URL invalidates signature.
        manifest.assets[0].url = "https://evil.example/mh.zip".into();
        let tampered = manifest.canonical_signing_payload();
        assert!(key.verify(&tampered, &sig_bytes).is_err());

        // Unsigned manifest fails verify_manifest_signature.
        assert!(verify_manifest_signature(&manifest).is_err());
        Ok(())
    }

    #[test]
    fn validate_update_url_enforces_https() {
        assert!(validate_update_url("https://github.com/org/repo/releases/a.zip").is_ok());
        assert!(validate_update_url("http://example.com/a.zip").is_err());
        assert!(validate_update_url("file:///tmp/a.zip").is_err());
    }
}
