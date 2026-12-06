# Mini Jarvis

Lightweight Windows 10/11 x64 desktop overlay assistant built on **Tauri 2** (Rust backend + WebView2 frontend).

## Architecture

- **Rust workspace (`src-tauri/`)**:
  - `mini-jarvis-core`: Config (`%APPDATA%/MiniJarvis/config.json`), Windows Credential Manager (`keyring`), model lifecycle.
  - `mini-jarvis-audio`: WASAPI capture/playback (`cpal` behind `audio-io` feature), VAD.
  - `mini-jarvis-ai`: BYOK Gemini & Groq clients, Whisper STT (`whisper-rs` behind `stt` feature), Kokoro TTS (`ort` behind `tts` feature).
  - `mini-jarvis-os-control`: Win32/UIA wrappers (`windows` crate) for monitors/DPI, screen capture, `SendInput` typing injection, and allow-listed app control.
  - `mini-jarvis`: Tauri 2 app shell, tray icon, first-party plugins (`global-shortcut`, `single-instance`, `autostart`, `clipboard-manager`), lazy windows (`mascot`, `panel`, `overlay`, `toast`).
- **Frontend (`src/`)**: Vanilla TypeScript + Vite with zero framework runtime.

## Development

```powershell
npm install
npm run build
cd src-tauri
cargo clippy --workspace -- -D warnings
cargo test --workspace
cargo build --release
```

## Releases & Code Signing

Release builds are produced by GitHub Actions (`.github/workflows/release.yml`) as NSIS and MSI installers on tagged releases (`v*`).

> **Note:** Installers are currently **unsigned** (no Authenticode certificate). Windows SmartScreen may prompt on first run.
