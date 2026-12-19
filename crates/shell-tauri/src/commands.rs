//! Thin `#[tauri::command]` IPC handlers forwarding directly to `LauncherService`.
//!
//! Every handler returns `Result<T, ErrorPayload>` so the web UI receives stable,
//! machine-readable error codes to translate into the active UI language.

use std::path::Path;
use std::process::Command;

use launcher_core::error::{ErrorCode, ErrorPayload};
use launcher_core::{
    AppSettings, DownloadJob, EngineUpdateStatus, EnqueueRequest, LibraryItem, MediaSearchResult,
    QueueSnapshot, SearchQuery, SettingsPatch,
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

/// Reveals a downloaded library item in the OS file manager.
/// Looks up the path strictly by `item_id` from the trusted library index so the
/// UI cannot pass arbitrary paths or shell arguments.
#[tauri::command]
pub async fn open_file_folder(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<(), ErrorPayload> {
    let library = state.service.get_library().await;
    let item = library
        .into_iter()
        .find(|i| i.item_id == item_id)
        .ok_or_else(|| ErrorPayload {
            code: ErrorCode::LibraryItemNotFound,
            detail: format!("library item not found: {item_id}"),
        })?;

    let target = Path::new(&item.file_path);
    let canonical = std::fs::canonicalize(target).or_else(|_| {
        target
            .parent()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "missing parent"))
            .and_then(std::fs::canonicalize)
    });

    let canonical = canonical.map_err(|err| ErrorPayload {
        code: ErrorCode::IoFailure,
        detail: format!("file or folder no longer exists: {err}"),
    })?;

    #[cfg(target_os = "windows")]
    let spawn_res = if canonical.is_file() {
        Command::new("explorer")
            .arg(format!("/select,{}", canonical.display()))
            .spawn()
    } else {
        Command::new("explorer").arg(&canonical).spawn()
    };

    #[cfg(target_os = "macos")]
    let spawn_res = if canonical.is_file() {
        Command::new("open").arg("-R").arg(&canonical).spawn()
    } else {
        Command::new("open").arg(&canonical).spawn()
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawn_res = {
        let dir = if canonical.is_file() {
            canonical.parent().unwrap_or(canonical.as_path())
        } else {
            canonical.as_path()
        };
        Command::new("xdg-open").arg(dir).spawn()
    };

    spawn_res.map(|_| ()).map_err(|err| ErrorPayload {
        code: ErrorCode::IoFailure,
        detail: format!("failed to open file manager: {err}"),
    })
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
pub async fn patch_settings(
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Result<AppSettings, ErrorPayload> {
    state
        .service
        .patch_settings(patch)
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
