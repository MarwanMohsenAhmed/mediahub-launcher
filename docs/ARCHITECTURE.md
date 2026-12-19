# MediaHub Launcher — Architecture & Performance Budget

## 1. Architectural Layers

```text
+----------------------------------------------------------------------+
|  UI Shell Layer (Swappable)                                          |
|  - Current: crates/shell-tauri (Tauri v2 thin glue) + ui/ (RTL Web)  |
|  - Future:  crates/shell-gpui  (Native Rust GPUI views)              |
+----------------------------------------------------------------------+
                       | Commands (async calls)     ^ Events (broadcast)
=======================|============================|===================
         GPUI-SWAP BOUNDARY: `Arc<LauncherService>` + `LauncherEvent`
=======================|============================|===================
+----------------------------------------------------------------------+
|  Application Core: crates/launcher-core (100% shell-agnostic)        |
|  - LauncherService (single facade for all shells)                    |
|  - DownloadQueue (bounded concurrency, throttled 4 Hz progress)      |
|  - LibraryStore (JSON-persisted local catalog)                       |
|  - SettingsStore (JSON-persisted config + weak-PC defaults)          |
|  - EnginePort trait (async seam to mediahub-rs)                      |
+----------------------------------------------------------------------+
                       |
                       v
+----------------------------------------------------------------------+
|  External Engine Dependency (NOT in this repo)                       |
|  - Default vertical slice: MockEngine                                |
|  - Production (`--features mediahub-engine`): mediahub-rs crate      |
+----------------------------------------------------------------------+
```

## 2. The GPUI-Swap Boundary

Everything inside `crates/launcher-core` compiles with **zero** knowledge of Tauri, WebView2, HTML, CSS, JavaScript, or GPUI:

- **Inbound**: Any shell holds `Arc<LauncherService>` and calls typed async methods (`search`, `enqueue`, `pause_job`, `resume_job`, `cancel_job`, `clear_finished`, `get_queue_snapshot`, `get_library`, `remove_library_item`, `get_settings`, `update_settings`).
- **Outbound**: Any shell calls `service.subscribe()` to receive a `tokio::sync::broadcast::Receiver<LauncherEvent>`.
  - `shell-tauri` forwards `LauncherEvent` to `app.emit("launcher:event", &event)`.
  - `shell-gpui` will read `LauncherEvent` on a background executor and call `cx.notify()` on its GPUI view state.
- **Localization boundary**: `launcher-core` contains **zero Arabic strings**. Errors return `LauncherError` with machine-readable `ErrorCode` variants (e.g., `EmptyQuery`, `JobNotFound`, `EngineFailure`). The shell maps `ErrorCode` to Arabic (or any future language).

## 3. Performance Budget (AMD Ryzen 3 3400G / 16 GB RAM)

| Metric | Target Budget | How We Achieve It |
| :--- | :--- | :--- |
| Cold startup (warm OS cache) | < 500 ms | Zero JS bundler/framework, ~25 KB static UI, system Arabic fonts (no webfont download), dark window background color to prevent white flash. |
| Idle CPU | < 0.5% | Zero `setInterval` polling, zero `requestAnimationFrame` loops, zero infinite CSS animations; UI updates only on IPC events. |
| Idle RAM | ~45–75 MB | Native Rust core (~10–15 MB) + single WebView2 renderer (~35–60 MB), avoiding Electron's ~250 MB baseline. |
| Progress IPC rate | <= 4 Hz per active job | `DownloadQueue` throttles progress ticks to 250 ms intervals; UI patches only the specific job's progress bar DOM node rather than re-rendering the whole list. |
| Concurrency & Codec safety | Max 2 active downloads, Avoid AV1 | `weak_pc_mode = true` by default caps active jobs to 2, requests 512 KiB chunks, and avoids AV1 so Vega 11 iGPU does not hit software decode spikes. |

## 4. `mediahub-rs` Integration (External `mh` Binary)

Because `mediahub-rs` is a separate repository (`MarwanMohsenAhmed/mediahub-rs`), `MediaHubAdapter` in `crates/launcher-core/src/engine/mediahub_adapter.rs` drives the external `mh` CLI binary as a subprocess over its `--json` interface (behind the `mediahub-engine` Cargo feature):

1. **Resolution order**: `MEDIAHUB_MH_BIN` env > part-updated binary in `<app-data>/engine/mh[.exe]` > `mh` on `PATH`.
2. **Search**: invokes `mh --json [--hl <hl>] [--gl <gl>] search --limit <n> -- <query>` with a timeout and parses JSON stdout.
3. **Download**: invokes `mh --json [--hl <hl>] [--gl <gl>] download -o <dir> [--weak-pc] [--audio-codec mp3] -- <url> <preset>`, streaming stderr progress lines and parsing the final JSON result on stdout.
4. **Cancellation & cleanup**: spawns with `CREATE_NO_WINDOW` on Windows / dedicated process groups on Unix and terminates the full process tree on pause or cancel.

Direct library linking (`mediahub-rs` as an optional Cargo dependency) is not part of the current design and would only be a future option if `mediahub-rs` later exposes a stable library crate.
