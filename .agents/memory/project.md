# Project Facts (`Mini Jarvis`)

- **Platform**: Windows 10/11 x64 only.
- **Stack**: Tauri 2 (`2.13.0`) + Rust backend (`core`, `audio`, `ai`, `os_control`, `mini-jarvis`), Vanilla TypeScript + Vite (`@tauri-apps/api` only runtime npm dep).
- **UI Source of Truth**: `mini-jarvis-ui-board.html` (radius 12/10/14, no pills, accent `#8fa6ff`, spring `cubic-bezier(.34,1.56,.64,1)`).
- **Windows**: `mascot` (always alive, inside `rcWork`, CSS-clipped), `panel` (lazy create/idle destroy, Rust-owned state), `overlay` (per-capture), `toast` (lazy non-activating for typing preview).
- **Budgets**: Idle process-tree RAM `< 150 MB` (mascot only, models unloaded); idle CPU `~0%`; app exe `< 15 MB` (`onnxruntime.dll` loaded dynamically from `%APPDATA%/MiniJarvis/models/`); CI `< 10 min` warm.
- **ML & Audio**: `whisper-rs` (`0.16.0`, `stt` feature), `ort` (`2.0.0-rc.15`, `tts` feature, `load-dynamic`), `cpal` (`0.18.2`, `audio-io` feature). Features off by default until M6/M7.
- **Push-to-Talk**: `Ctrl+Alt` modifier chord (not bare `Space`).
- **CI/CD**: GitHub Actions on `windows-latest` (`ci.yml` on push/PR + `workflow_dispatch` all-features; `release.yml` on `v*` tags, unsigned NSIS/MSI draft).
- **2026-12-06 (R1/R2 Rework)**: Plan order superseded to `R1, M4, M6, R2, M3, M5, M7, M8, M9`. Mascot click opens lazy `menu` (`Dictate`, `Ask`, `Do`), `listening` window for dictation, compact `ask` window, separate `settings` window, and `notes` fallback editor (`%APPDATA%/MiniJarvis/notes/`).
