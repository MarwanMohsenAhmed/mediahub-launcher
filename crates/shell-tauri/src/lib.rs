//! Thin Tauri v2 shell wiring `ui/` to `launcher-core`.
//!
//! Contains **zero** business logic. Everything delegates directly to
//! `Arc<LauncherService>` managed by Tauri.

mod commands;
mod events;

use std::path::PathBuf;
use std::sync::Arc;

use launcher_core::{EnginePort, LauncherService, MockEngine};
use tauri::Manager;
use tracing::{error, info};

/// Managed Tauri state wrapping the shell-agnostic core service.
pub struct AppState {
    pub service: Arc<LauncherService>,
}

/// Selects the active `EnginePort` implementation at compile time.
fn build_engine() -> Arc<dyn EnginePort> {
    #[cfg(feature = "mediahub-engine")]
    {
        Arc::new(launcher_core::engine::mediahub_adapter::MediaHubAdapter::new())
    }

    #[cfg(not(feature = "mediahub-engine"))]
    {
        Arc::new(MockEngine::default())
    }
}

/// Launches the Tauri v2 desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let result = tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from(".mediahub-launcher-data"));

            let default_download_dir = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| app_data_dir.join("downloads"))
                .join("MediaHub")
                .to_string_lossy()
                .into_owned();

            let engine = build_engine();
            info!(engine = engine.engine_name(), "Starting MediaHub Launcher");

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
            commands::get_settings,
            commands::update_settings,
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
