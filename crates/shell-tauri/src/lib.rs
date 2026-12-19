//! Thin Tauri v2 shell wiring `ui/` to `launcher-core`.
//!
//! Contains **zero** business logic. Everything delegates directly to
//! `Arc<LauncherService>` managed by Tauri.

mod commands;
mod events;

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(not(feature = "mediahub-engine"))]
use launcher_core::MockEngine;
use launcher_core::{EnginePort, LauncherService};
use tauri::Manager;
use tracing::{error, info, warn};

/// Managed Tauri state wrapping the shell-agnostic core service.
pub struct AppState {
    pub service: Arc<LauncherService>,
}

/// Selects the active `EnginePort` implementation at compile time and binds it
/// directly to `app_data_dir` so part-updated engines are always discovered.
fn build_engine(app_data_dir: &Path) -> Arc<dyn EnginePort> {
    #[cfg(feature = "mediahub-engine")]
    {
        Arc::new(
            launcher_core::engine::mediahub_adapter::MediaHubAdapter::with_data_dir(
                app_data_dir.to_path_buf(),
            ),
        )
    }

    #[cfg(not(feature = "mediahub-engine"))]
    {
        let _ = app_data_dir;
        Arc::new(MockEngine::default())
    }
}

/// Initializes tracing to `<app_data_dir>/logs/launcher.log` (falling back to
/// stderr) so Windows GUI builds (`windows_subsystem = "windows"`) preserve logs.
fn init_logging(app_data_dir: &Path) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let log_dir = app_data_dir.join("logs");
    if std::fs::create_dir_all(&log_dir).is_ok() {
        let log_path = log_dir.join("launcher.log");
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(Mutex::new(file))
                .try_init();
            return;
        }
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .try_init();
}

/// Launches the Tauri v2 desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let (app_data_dir, used_fallback) = match app.path().app_data_dir() {
                Ok(dir) => (dir, false),
                Err(_) => (PathBuf::from(".mediahub-launcher-data"), true),
            };

            init_logging(&app_data_dir);
            if used_fallback {
                warn!(
                    path = %app_data_dir.display(),
                    "OS app_data_dir unavailable; falling back to local directory"
                );
            }

            let default_download_dir = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| app_data_dir.join("downloads"))
                .join("MediaHub")
                .to_string_lossy()
                .into_owned();

            let engine = build_engine(&app_data_dir);
            info!(
                engine = engine.engine_name(),
                data_dir = %app_data_dir.display(),
                "Starting MediaHub Launcher"
            );

            // Initialize async stores synchronously during setup on Tauri's runtime.
            let service = tauri::async_runtime::block_on(LauncherService::new(
                app_data_dir,
                default_download_dir,
                engine,
            ));
            let service = Arc::new(service);

            // Spawn the single push-event forwarder (LauncherEvent -> Tauri webview).
            events::spawn_event_bridge(app.handle().clone(), Arc::clone(&service));

            app.manage(AppState { service });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::search_media,
            commands::enqueue_download,
            commands::pause_download,
            commands::resume_download,
            commands::cancel_download,
            commands::clear_finished_downloads,
            commands::get_queue_snapshot,
            commands::get_library,
            commands::remove_library_item,
            commands::open_file_folder,
            commands::get_settings,
            commands::update_settings,
            commands::patch_settings,
            commands::get_engine_update_status,
            commands::check_engine_update,
            commands::apply_engine_update,
            commands::rollback_engine_update,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        error!(error = %err, "Failed to run MediaHub Launcher");
    }
}
