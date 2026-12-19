//! Typed error definitions for `launcher-core`.
//!
//! Errors carry a stable, machine-readable [`ErrorCode`] so UI shells can render
//! localized messages without embedding localized text in Rust code.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Convenience result alias used throughout `launcher-core`.
pub type Result<T> = std::result::Result<T, LauncherError>;

/// Machine-readable error codes mapped to localized strings by the UI shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    EmptyQuery,
    JobNotFound,
    DuplicateJob,
    InvalidStateTransition,
    LibraryItemNotFound,
    InvalidSettings,
    EngineFailure,
    IoFailure,
    SerializationFailure,
}

/// Primary error type returned across the shell boundary.
#[derive(Debug, Error)]
pub enum LauncherError {
    #[error("search query must not be empty")]
    EmptyQuery,

    #[error("download job not found: {0}")]
    JobNotFound(String),

    #[error("an active download already exists for this URL and format")]
    DuplicateJob,

    #[error("invalid job state transition for job {job_id}: {reason}")]
    InvalidStateTransition { job_id: String, reason: String },

    #[error("library item not found: {0}")]
    LibraryItemNotFound(String),

    #[error("invalid settings value: {0}")]
    InvalidSettings(String),

    #[error("engine error: {0}")]
    EngineFailure(String),

    #[error("filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Serializable error payload sent across IPC (Tauri) or rendered by GPUI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorPayload {
    pub code: ErrorCode,
    pub detail: String,
}

impl LauncherError {
    /// Returns the stable machine-readable code for UI localization.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::EmptyQuery => ErrorCode::EmptyQuery,
            Self::JobNotFound(_) => ErrorCode::JobNotFound,
            Self::DuplicateJob => ErrorCode::DuplicateJob,
            Self::InvalidStateTransition { .. } => ErrorCode::InvalidStateTransition,
            Self::LibraryItemNotFound(_) => ErrorCode::LibraryItemNotFound,
            Self::InvalidSettings(_) => ErrorCode::InvalidSettings,
            Self::EngineFailure(_) => ErrorCode::EngineFailure,
            Self::Io(_) => ErrorCode::IoFailure,
            Self::Serialization(_) => ErrorCode::SerializationFailure,
        }
    }

    /// Converts this error into a shell-safe serializable payload.
    pub fn to_payload(&self) -> ErrorPayload {
        ErrorPayload {
            code: self.code(),
            detail: self.to_string(),
        }
    }
}
