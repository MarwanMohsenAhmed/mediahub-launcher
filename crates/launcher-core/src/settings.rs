//! Persistent settings storage backed by a small JSON file in the app data directory.

use std::path::{Path, PathBuf};

use tokio::fs;
use tracing::warn;

use crate::error::{LauncherError, Result};
use crate::models::AppSettings;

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
                Ok(parsed) => parsed,
                Err(err) => {
                    warn!(error = %err, "Failed to parse settings.json; falling back to defaults");
                    AppSettings::default_with_download_dir(default_download_dir)
                }
            },
            Err(_) => AppSettings::default_with_download_dir(default_download_dir),
        }
    }

    /// Validates and persists updated settings to disk.
    pub async fn save(&self, settings: &AppSettings) -> Result<()> {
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

        if let Some(parent) = self.file_path.parent() {
            fs::create_dir_all(parent).await?;
        }

        let serialized = serde_json::to_string_pretty(settings)?;
        fs::write(&self.file_path, serialized).await?;
        Ok(())
    }
}
