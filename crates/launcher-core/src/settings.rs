//! Persistent settings storage backed by an atomically written JSON file in
//! the app data directory.

use std::path::{Path, PathBuf};

use tokio::fs;
use tracing::warn;

use crate::error::{LauncherError, Result};
use crate::io::atomic_write_string;
use crate::models::AppSettings;

/// Supported UI language codes.
const SUPPORTED_UI_LANGUAGES: &[&str] = &["ar", "en"];

/// Manages reading, validating, and atomically saving [`AppSettings`].
#[derive(Debug, Clone)]
pub struct SettingsStore {
    file_path: PathBuf,
}

impl SettingsStore {
    /// Creates a store pointing at `<data_dir>/settings.json`.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            file_path: data_dir.join("settings.json"),
        }
    }

    /// Loads persisted settings or returns weak-PC-hardened defaults if missing/corrupt.
    pub async fn load_or_default(&self, default_download_dir: String) -> AppSettings {
        match fs::read_to_string(&self.file_path).await {
            Ok(raw) => match serde_json::from_str::<AppSettings>(&raw) {
                Ok(mut parsed) => {
                    if !SUPPORTED_UI_LANGUAGES.contains(&parsed.ui_language.as_str()) {
                        parsed.ui_language = "ar".to_string();
                    }
                    if parsed.download_dir.trim().is_empty() {
                        parsed.download_dir = default_download_dir;
                    }
                    parsed
                }
                Err(err) => {
                    warn!(error = %err, "Failed to parse settings.json; falling back to defaults");
                    AppSettings::default_with_download_dir(default_download_dir)
                }
            },
            Err(_) => AppSettings::default_with_download_dir(default_download_dir),
        }
    }

    /// Validates and atomically persists updated settings to disk.
    pub async fn save(&self, settings: &AppSettings) -> Result<()> {
        validate_settings(settings)?;
        let serialized = serde_json::to_string_pretty(settings)?;
        atomic_write_string(&self.file_path, &serialized).await
    }
}

fn is_valid_locale_token(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 16
        && !trimmed.starts_with('-')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Validates all persisted settings fields before writing or applying them.
pub fn validate_settings(settings: &AppSettings) -> Result<()> {
    if settings.download_dir.trim().is_empty() {
        return Err(LauncherError::InvalidSettings(
            "download_dir must not be empty".to_string(),
        ));
    }
    if settings.max_concurrent_downloads == 0 || settings.max_concurrent_downloads > 8 {
        return Err(LauncherError::InvalidSettings(
            "max_concurrent_downloads must be between 1 and 8".to_string(),
        ));
    }
    if !SUPPORTED_UI_LANGUAGES.contains(&settings.ui_language.as_str()) {
        return Err(LauncherError::InvalidSettings(format!(
            "unsupported ui_language: {}",
            settings.ui_language
        )));
    }
    if !is_valid_locale_token(&settings.engine_hl) {
        return Err(LauncherError::InvalidSettings(
            "engine_hl must be a valid locale code (e.g. ar, en)".to_string(),
        ));
    }
    if !is_valid_locale_token(&settings.engine_gl) {
        return Err(LauncherError::InvalidSettings(
            "engine_gl must be a valid region code (e.g. EG, US)".to_string(),
        ));
    }
    Ok(())
}
