# MediaHub Launcher

A standalone, lightweight Arabic-first (full RTL) desktop launcher built with **Tauri v2** and a shell-agnostic Rust core (`launcher-core`).

This repository is **strictly separate** from `mediahub-rs`. It consumes `mediahub-rs` as an external library/engine dependency behind a clean async trait (`EnginePort`), and isolates all Tauri/WebView glue inside `crates/shell-tauri` so the UI shell can later be swapped to **GPUI** without rewriting core logic.

## Target Hardware & Performance Budget

Designed for weak PCs (baseline: **AMD Ryzen 5 3400G, Vega 11 iGPU, 16 GB RAM, Windows 10/11**):
- **Zero frontend frameworks or bundlers**: Plain HTML5 + CSS Logical Properties + Vanilla ES Modules (~61 KB total, 21 KB gzipped, zero `node_modules`).
- **Low idle overhead**: Purely event-driven IPC (zero polling timers, zero `requestAnimationFrame` loops, zero CSS `backdrop-filter` blur).
- **Weak-PC defaults enabled out of the box**: Concurrency capped at 2 active downloads, 512 KiB chunk size hint, and `avoid_av1 = true` to protect Vega 11 from software AV1 decode spikes.

## Prerequisites (Windows)

1. **Rust toolchain** (1.80+): https://rustup.rs/
2. **WebView2 Runtime**: Pre-installed on Windows 10/11.
3. **Tauri v2 CLI**:
   ```powershell
   cargo install tauri-cli --version "^2" --locked
   ```
   *(Notice: Node.js and npm are **not** required because `ui/` uses native ES modules with zero build step.)*

## Running in Development

From the repository root:

```powershell
cargo tauri dev --manifest-path crates/shell-tauri/Cargo.toml
```

> **Warning:** this default build uses `MockEngine` — search results and
> downloads are fake. For the real `mediahub-rs` engine, see
> "Linking the Real `mediahub-rs` Engine" below.

Or `cd crates/shell-tauri` and run:

```powershell
cargo tauri dev
```

### Quick UI-Only Browser Preview (Optional)

You can also open `ui/index.html` via any local static server (e.g. `python -m http.server 8080 -d ui`). When `window.__TAURI__` is absent, `ui/js/bridge.js` automatically switches to an in-browser mock bridge so you can inspect the Arabic RTL layout immediately.

## Running Core Unit Tests

`launcher-core` has zero Tauri or UI dependencies, so its unit tests run natively in seconds:

```powershell
cargo test -p launcher-core
```

## Building a Windows `.exe` Installer (NSIS & MSI)

From `crates/shell-tauri`:

```powershell
cargo tauri build
```

Tauri v2 compiles the release binary with `opt-level = "s"` + thin LTO and produces installers in:
- `target/release/bundle/nsis/MediaHub Launcher_0.1.0_x64-setup.exe`
- `target/release/bundle/msi/MediaHub Launcher_0.1.0_x64_en-US.msi`

## Linking the Real `mediahub-rs` Engine

The real engine is the external `mh` binary from
[mediahub-rs](https://github.com/MarwanMohsenAhmed/mediahub-rs), driven over
its `--json` interface (search, download, per-second progress). No library
dependency and no code changes are needed: the adapter is already complete
behind the `mediahub-engine` Cargo feature.

1. Get `mh.exe` from a mediahub-rs release (or build it from that repo) and
   put it somewhere stable, e.g. `C:\MediaHub\mh.exe`. Adaptive downloads
   also need `ffmpeg.exe` on `PATH`.
2. Point the launcher at it (skip this if `mh` is already on `PATH`):

   ```powershell
   $env:MEDIAHUB_MH_BIN = "C:\MediaHub\mh.exe"
   ```

3. Run with the real engine enabled:

   ```powershell
   cargo tauri dev --manifest-path crates/shell-tauri/Cargo.toml --features mediahub-engine
   ```

   For a release installer with the real engine, add the same flag:
   `cargo tauri build --features mediahub-engine` (from `crates/shell-tauri`).

The startup log prints the active engine name (`mediahub-rs (mh binary)` vs
`mock-engine`), so you can confirm which one you are running.

See `docs/ARCHITECTURE.md` for the full architectural blueprint, threading model, IPC contract, and GPUI swap boundary.

## Part (engine-only) update

The launcher and the `mh` engine update separately. Engine fixes ship as a
small verified swap, not a full reinstall:

1. Launcher fetches an engine manifest (`version` + per-OS/arch asset
   `url`, `sha256`, `size_bytes`).
2. It downloads only the engine asset for this platform.
3. SHA-256 and size are verified; a mismatch refuses the install.
4. The new engine is atomically swapped into `<app-data>/engine/mh[.exe]`;
   the previous engine is kept as `mh.old` for one-step rollback.

Implemented in `crates/launcher-core/src/engine_update.rs` (tested:
install/verify/rollback/hash-refusal). Resolution order for the engine
binary: `MEDIAHUB_MH_BIN` env > part-updated engine in app data > `mh` on PATH.
The launcher itself still updates via a new installer when the UI changes.
