//! Shell-agnostic core library for MediaHub Launcher.
//!
//! # Architectural Contract
//! This crate intentionally has **zero** dependencies on Tauri, WebView2, GPUI,
//! or any UI framework, and contains **zero** localized UI strings.
//! Any desktop shell (currently `shell-tauri`, later `shell-gpui`) interacts
//! exclusively through [`LauncherService`] and subscribes to [`LauncherEvent`].

pub mod engine;
pub mod engine_update;
pub mod error;
pub mod io;
pub mod library;
pub mod models;
pub mod queue;
pub mod service;
pub mod settings;

pub use engine::{EnginePort, MockEngine};
pub use engine_update::EngineUpdateStatus;
pub use error::{ErrorCode, LauncherError, Result};
pub use models::{
    AppSettings, DownloadFormat, DownloadJob, EnqueueRequest, JobStatus, LauncherEvent,
    LibraryItem, MediaSearchResult, QueueSnapshot, QueueSummary, SearchQuery, SettingsPatch,
};
pub use service::LauncherService;
