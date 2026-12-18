# Future `shell-gpui` Swap Target

This directory documents how a native Rust **GPUI** frontend replaces `crates/shell-tauri` + `ui/` without modifying a single line inside `crates/launcher-core`.

## Exact Integration Steps

1. Add `crates/shell-gpui` to the root `Cargo.toml` `[workspace].members`.
2. Depend on `launcher-core = { path = "../launcher-core" }` and `gpui`.
3. Create `Arc<LauncherService>` once at startup (passing the same OS data directory and `EnginePort`).
4. Subscribe a GPUI root entity to `service.subscribe()`:
   ```rust
   let mut rx = service.subscribe();
   cx.spawn(|this, mut cx| async move {
       while let Ok(event) = rx.recv().await {
           let _ = this.update(&mut cx, |view, cx| {
               view.apply_event(event);
               cx.notify();
           });
       }
   }).detach();
   ```
5. Bind GPUI buttons/inputs directly to `service.search(...)`, `service.enqueue(...)`, `service.pause_job(...)`, `service.update_settings(...)`, etc.
6. Remove `crates/shell-tauri` and `ui/` whenever you are ready to ship GPUI-only — `launcher-core` and `mediahub-rs` remain completely untouched.
