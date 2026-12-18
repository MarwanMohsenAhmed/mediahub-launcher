# MediaHub Launcher

A standalone, lightweight Arabic-first (full RTL) desktop launcher built with **Tauri v2** and a shell-agnostic Rust core (`launcher-core`).

This repository is **strictly separate** from `mediahub-rs`. It consumes `mediahub-rs` as an external library/engine dependency behind a clean async trait (`EnginePort`), and isolates all Tauri/WebView glue inside `crates/shell-tauri` so the UI shell can later be swapped to **GPUI** without rewriting core logic.

## Target Hardware & Performance Budget

Designed for weak PCs (baseline: **AMD Ryzen 3 3400G, Vega 11 iGPU, 16 GB RAM, Windows 10/11**):
- **Zero frontend frameworks or bundlers**: Plain HTML5 + CSS Logical Properties + Vanilla ES Modules (~25 KB total, zero `node_modules`).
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

By default, this vertical slice runs against `MockEngine` so the repo compiles and runs standalone with zero external checkouts.

To link your local or Git `mediahub-rs` repository:
1. Open `crates/launcher-core/Cargo.toml` and uncomment the `mediahub-rs` optional dependency (either `path = "../../../mediahub-rs"` or `git = "https://github.com/MarwanMohsenAhmed/mediahub-rs.git"`).
2. Complete the method calls inside `crates/launcher-core/src/engine/mediahub_adapter.rs` to match your exact `mediahub-rs` library crate exports.
3. Build with the feature enabled:
   ```powershell
   cargo tauri dev --manifest-path crates/shell-tauri/Cargo.toml -- --features mediahub-engine
   ```

See `docs/ARCHITECTURE.md` for the full architectural blueprint, threading model, IPC contract, and GPUI swap boundary.
