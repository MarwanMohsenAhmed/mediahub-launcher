//! Desktop binary entry point for the Tauri v2 shell.
//!
//! Suppresses the Windows console window in release builds while delegating all
//! initialization to `mediahub_launcher_lib::run()`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mediahub_launcher_lib::run();
}
