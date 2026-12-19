//! Thin `#[tauri::command]` IPC handlers forwarding directly to `LauncherService`.
//!
//! Every handler returns `Result<T, ErrorPayload>` so the web UI receives stable,
//! machine-readable error codes to translate into Arabic.

use launcher_core::error::ErrorPayload;
use launcher_core::{
    AppSettings, DownloadJob, EngineUpdateStatus, EnqueueRequest, LibraryItem, MediaSearchResult,
    QueueSnapshot, SearchQuery,
};
use serde::Serialize;
use tauri::State;

use crate::AppState;

/// Basic runtime metadata displayed in the Settings screen.
#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub app_version: &'static str,
    pub engine_name: &'static str,
    pub shell_name: &'static str,
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        app_version: env!("CARGO_PKG_VERSION"),
        engine_name: state.service.engine_name(),
        shell_name: "tauri-v2",
    }
}

#[tauri::command]
pub async fn search_media(
    state: State<'_, AppState>,
    query: SearchQuery,
) -> Result<Vec<MediaSearchResult>, ErrorPayload> {
    state
        .service
        .search(query)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn enqueue_download(
    state: State<'_, AppState>,
    request: EnqueueRequest,
) -> Result<DownloadJob, ErrorPayload> {
    state
        .service
        .enqueue(request)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn pause_download(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, ErrorPayload> {
    state
        .service
        .pause_job(&job_id)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn resume_download(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, ErrorPayload> {
    state
        .service
        .resume_job(&job_id)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn cancel_download(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, ErrorPayload> {
    state
        .service
        .cancel_job(&job_id)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn clear_finished_downloads(
    state: State<'_, AppState>,
) -> Result<QueueSnapshot, ErrorPayload> {
    Ok(state.service.clear_finished().await)
}

#[tauri::command]
pub async fn get_queue_snapshot(state: State<'_, AppState>) -> Result<QueueSnapshot, ErrorPayload> {
    Ok(state.service.get_queue_snapshot().await)
}

#[tauri::command]
pub async fn get_library(state: State<'_, AppState>) -> Result<Vec<LibraryItem>, ErrorPayload> {
    Ok(state.service.get_library().await)
}

#[tauri::command]
pub async fn remove_library_item(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<Vec<LibraryItem>, ErrorPayload> {
    state
        .service
        .remove_library_item(&item_id)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, ErrorPayload> {
    Ok(state.service.get_settings().await)
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, ErrorPayload> {
    state
        .service
        .update_settings(settings)
        .await
        .map_err(|err| err.to_payload())
}

#[tauri::command]
pub async fn get_engine_update_status(
    state: State<'_, AppState>,
) -> Result<EngineUpdateStatus, ErrorPayload> {
    Ok(state.service.engine_update_status())
}
#[tauri::command]
pub async fn check_engine_update(
    state: State<'_, AppState>,
) -> Result<EngineUpdateStatus, ErrorPayload> {
    state
        .service
        .check_engine_update()
        .await
        .map_err(|e| e.to_payload())
}
#[tauri::command]
pub async fn apply_engine_update(
    state: State<'_, AppState>,
) -> Result<EngineUpdateStatus, ErrorPayload> {
    state
        .service
        .apply_engine_update()
        .await
        .map_err(|e| e.to_payload())
}
#[tauri::command]
pub async fn rollback_engine_update(
    state: State<'_, AppState>,
) -> Result<EngineUpdateStatus, ErrorPayload> {
    state
        .service
        .rollback_engine_update()
        .await
        .map_err(|e| e.to_payload())
}
