//! Local downloaded media library index persisted as JSON.
//!
//! Keeps startup fast and dependency-free (no SQLite C build required for the
//! vertical slice). Can be swapped to SQLite behind this same module later if
//! a user accumulates tens of thousands of items.

use std::path::{Path, PathBuf};

use tokio::fs;
use tracing::warn;

use crate::error::{LauncherError, Result};
use crate::models::LibraryItem;

/// Manages the persisted catalog of completed downloads.
#[derive(Debug, Clone)]
pub struct LibraryStore {
    file_path: PathBuf,
}

impl LibraryStore {
    /// Creates a store pointing at `<data_dir>/library.json`.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            file_path: data_dir.join("library.json"),
        }
    }

    /// Loads all library items from disk, returning an empty list if none exist yet.
    pub async fn load(&self) -> Vec<LibraryItem> {
        match fs::read_to_string(&self.file_path).await {
            Ok(raw) => match serde_json::from_str::<Vec<LibraryItem>>(&raw) {
                Ok(items) => items,
                Err(err) => {
                    warn!(error = %err, "Failed to parse library.json; starting with empty library");
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        }
    }

    /// Persists the full library snapshot to disk.
    pub async fn save(&self, items: &[LibraryItem]) -> Result<()> {
        if let Some(parent) = self.file_path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let serialized = serde_json::to_string_pretty(items)?;
        fs::write(&self.file_path, serialized).await?;
        Ok(())
    }

    /// Helper that removes an item by ID or returns [`LauncherError::LibraryItemNotFound`].
    pub fn remove_in_memory(items: &mut Vec<LibraryItem>, item_id: &str) -> Result<()> {
        let before = items.len();
        items.retain(|entry| entry.item_id != item_id);
        if items.len() == before {
            return Err(LauncherError::LibraryItemNotFound(item_id.to_string()));
        }
        Ok(())
    }
}
