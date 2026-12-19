//! Event bridge forwarding `launcher_core::LauncherEvent` to the Tauri webview.
//!
//! Spawns a single lightweight async task that emits on channel `"launcher:event"`.
//! If the receiver ever lags under extreme burst load, it resynchronizes queue,
//! library, and settings snapshots rather than leaving any view stale.

use std::sync::Arc;

use launcher_core::{LauncherEvent, LauncherService};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::error::RecvError;
use tracing::warn;

/// Event channel name listened to by `ui/js/bridge.js`.
pub const LAUNCHER_EVENT_CHANNEL: &str = "launcher:event";

/// Starts the background task forwarding core events to the Tauri frontend.
pub fn spawn_event_bridge(app: AppHandle, service: Arc<LauncherService>) {
    let mut rx = service.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => {
                    if let Err(err) = app.emit(LAUNCHER_EVENT_CHANNEL, &event) {
                        warn!(error = %err, "Failed to emit launcher event to webview");
                    }
                }
                Err(RecvError::Lagged(skipped)) => {
                    warn!(
                        skipped,
                        "Event bridge lagged; resynchronizing queue, library, and settings snapshots"
                    );
                    let snapshot = service.get_queue_snapshot().await;
                    let _ = app.emit(
                        LAUNCHER_EVENT_CHANNEL,
                        &LauncherEvent::QueueChanged(snapshot),
                    );
                    let library = service.get_library().await;
                    let _ = app.emit(
                        LAUNCHER_EVENT_CHANNEL,
                        &LauncherEvent::LibraryChanged(library),
                    );
                    let settings = service.get_settings().await;
                    let _ = app.emit(
                        LAUNCHER_EVENT_CHANNEL,
                        &LauncherEvent::SettingsChanged(settings),
                    );
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}
