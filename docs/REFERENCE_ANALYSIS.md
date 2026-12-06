# Reference Analysis: `nus-companion` & `nus`

This document analyzes [potlakai/nus-companion](https://github.com/potlakai/nus-companion) and [Potlakai/nus](https://github.com/Potlakai/nus) based on direct inspection of their source files, and maps their Electron/Node patterns to Mini Jarvis's Tauri 2 + Rust architecture.

---

## 1. Repository Overview

### `Potlakai/nus` (`create-nus` v1.0.1)
- **What it is**: A zero-dependency Node.js CLI scaffolder (`bin/cli.js`) that copies a Markdown-based semester workspace template (`template/`) into a target directory and provides Claude Code slash commands (`.claude/commands/brief.md`, `capture.md`, `due.md`, `level.md`, `quest.md`, `setup.md`).
- **Relevance to Mini Jarvis**: Minimal code overlap; it is a CLI template generator rather than a desktop app. Its UX philosophy (local-first, fast capture, low-friction brief) informs Mini Jarvis's assistant workflows.

### `potlakai/nus-companion` (v0.1.36)
- **What it is**: An Electron 43 (`electron ^43.8.13`) desktop companion for Windows 10/11 x64 (with macOS beta support) featuring a transparent always-on-top overlay ("The Knot"), a dashboard window (`companion/home/`), local STT/TTS (`sherpa-onnx-node`, `onnxruntime-node`), local SQLite (`sql.js`), and multi-provider LLM support (`@google/genai`, `@anthropic-ai/sdk`, `openai`).
- **Process split**:
  - `src/main-companion.js`: App lifecycle, single-instance lock, `home` dashboard `BrowserWindow`, `ai.js`, `secrets.js`, `db.js`, `autostart.js`.
  - `companion/index.js`: Overlay `BrowserWindow`, `Tray`, `globalShortcut`, `overlayMouse`, STT/LLM/TTS, Guide/Hands/Dictation orchestration.
  - `companion/preload.js` & `companion/home/preload.js`: `contextBridge` IPC bridges (`window.nus`, `window.home`).

---

## 2. Feature-by-Feature Analysis

### 2.1 Mascot / Dock Behavior (`companion/index.js`, `companion/src/knot-moves.js`, `companion/src/overlay-mouse.js`)
- **Window model**: `nus-companion` creates a **single full-workArea transparent overlay `BrowserWindow`** (`frame: false, transparent: true, hasShadow: false, skipTaskbar: true, alwaysOnTop: true, type: 'toolbar'` on Windows).
- **Click-through**: `overlayMouse` (`companion/src/overlay-mouse.js`) toggles `win.setIgnoreMouseEvents(v, { forward: true })` based on renderer hover events (`window.nus.setIgnoreMouse(true/false)`), so the full-screen window is click-through everywhere except the Knot corner, island pill, or chat bubbles.
- **Positioning & Docking**:
  - Supports corner docking (`tl`, `tr`, `bl`, `br`), free fractional coordinates (`knotPos` `{ fx, fy }` per display), and an "Island" top-center pill mode (`knotIsland`).
  - `sampleBackdrop()` queries a Windows UIA/screen probe (`probe.ps1` `screen.luma`) behind the Knot and emits `knot:backdrop` `{ luma }` so the Knot adapts contrast.
- **Topmost Guard**: `createOnTopGuard` (`companion/src/win/on-top.js`) polls `win.isAlwaysOnTop()` and `probe.request('win.covered')` to reassert `WS_EX_TOPMOST` when Windows fullscreen apps strip it.
- **Tray & Hotkeys**:
  - `Tray` (`companion/tray-icon.png`) toggles overlay visibility on click and exposes a context menu (Show/Hide, Move Knot, Island mode, Screen-share protection via `setContentProtection` / `WDA_EXCLUDEFROMCAPTURE`, Dashboard, Quit).
  - Global shortcuts: `Ctrl+Shift+Space` (toggle), `Ctrl+Shift+X` (panic hide), `Ctrl+Shift+T` (select at cursor), `Ctrl+Alt` (push-to-talk chord).
- **Single Instance**: `app.requestSingleInstanceLock()` in `src/main-companion.js`; second-instance ignores `--autostart` and focuses the dashboard.

**Mini Jarvis adaptation**: Instead of one giant full-screen click-through window always alive, Mini Jarvis uses **three lazy windows** (`mascot` tiny fixed-size edge-docked window, `panel` created on open and destroyed on idle, `overlay` created per capture and destroyed after). This avoids keeping a full-screen WebView2 backing surface allocated 24/7.

---

### 2.2 Region-Selection Flow (`companion/index.js`, `companion/src/screen.js`, `companion/src/guide/region.js`)
- **Actual behavior in `nus-companion`**: Explicitly notes `// no region picker, no second composer` (`companion/index.js:7090`). Pressing `Ctrl+Shift+T` (`selectAtCursor`) runs:
  1. `controlUnderCursor()` (UI Automation element under mouse via `probe.ps1` on Windows) in parallel with `captureDisplay()` (`electron.desktopCapturer.getSources`).
  2. Rejects sensitive fields (`/password|passcode|card number|cvv|ssn/i`).
  3. Sends normalized `boxNorm` (`{ x, y, w, h }`) to the renderer (`guide:target`, `quick:open`).
  4. `answerSelection(text)` downscales the screenshot to max 1280px JPEG (`quality: 78`) and sends it to `llm.complete(..., { imageDataUrl, json: true })`, expecting `{"answer", "walk"}`.

**Mini Jarvis adaptation**: Mini Jarvis implements a true **drag-rectangle region-selection overlay** (`overlay` window) on a global hotkey, captures the selected monitor/region via Windows Graphics Capture (or `BitBlt`/DXGI fallback), and sends the cropped image to the vision model with explicit action modes (`ask`, `translate`, `calculate`, `copy-text`).

---

### 2.3 Typing-Injection Method (`companion/src/reflex/hands.ps1`, `companion/src/dictate.js`)
- **Windows (`hands.ps1`)**:
  - Persistent PowerShell sidecar speaking JSON lines over stdin/stdout, embedding a C# P/Invoke class `NusHands`.
  - **Safety checks**: `Ensure-Target` activates `req.hwnd` (`SetForegroundWindow` with Alt-key tap to bypass foreground lock), refuses if `FgPid() == selfPid`, and refuses if UIA `FocusedElement.Current.IsPassword` is true.
  - **Primary method (`keys.text`)**: Saves current clipboard (`Save-Clip`), writes text to clipboard, sends `Ctrl+V` (`keybd_event`), polls UIA `ValuePattern`/`TextPattern` up to 900ms to verify insertion, then restores previous clipboard (`Restore-Clip`).
  - **Direct Unicode fallback**: `NusHands.Text()` uses Win32 `SendInput` with `KEYEVENTF_UNICODE` (`0x0004`) in batches of 64 `INPUT` structs.
  - **Dictation (`dictate.js`)**: `Ctrl+Win` chord checks `focus.text` via `probe.ps1`, transcribes locally, and injects via `keys.text` (`retype: false`).

**Mini Jarvis adaptation**: Port `NusHands` directly to pure Rust using the `windows` crate (`SendInput` with `KEYEVENTF_UNICODE`, `GetForegroundWindow`, `GetWindowThreadProcessId`, `OpenProcess` / elevation check via `GetTokenInformation` `TokenElevation` so typing into admin windows fails cleanly with a clear error, plus a cancel hotkey).

---

### 2.4 App Open / Close Method (`companion/src/hands/actions.js`)
- **Open (`open_app`)**:
  - Searches discovered installed apps.
  - First tries `win.activate` (`Get-Process` matching `ProcessName` / `MainWindowTitle` + `SetForegroundWindow`).
  - If not running, launches the app (`launchApp`) and polls `awaitFront()` until foregrounded.
  - Browser URLs (`open_url`) look up `reg.exe` `App Paths\<exe>` and `spawn(exe, [url], { detached: true })`.
- **Close**: `nus-companion` has **no** dedicated `close_app` tool; it only sends `Ctrl+W` / `Alt+F4` via `press` (e.g., `focus-guard.js` closes distracting browser tabs with `Ctrl+W`).

**Mini Jarvis adaptation**: Implement `app.open` (Start Menu `.lnk` / App Paths / UWP AUMIDs / explicit paths) and `app.close` (allow-listed, confirmation prompt, graceful `WM_CLOSE` first, never force-kill without explicit confirmation) in Rust `os_control`.

---

### 2.5 Prompt & Tool Design (`companion/src/hands/prompt.js`, `companion/src/llm.js`, `companion/src/prompts.js`)
- **Hands Agent (`hands/prompt.js`)**: Uses inline text tags parsed from the LLM stream rather than JSON-schema tool calling:
  - `[GOAL: ...]`, `[DO:click {...}]`, `[DO:type {...}]`, `[DO:press {...}]`, `[DO:scroll {...}]`, `[DO:drag {...}]`, `[DO:open_app {...}]`, `[DO:open_url {...}]`, `[DO:web_search {...}]`, `[DO:find_files {...}]`, `[DO:open_file {...}]`, `[DO:wait {...}]`, `[DO:look {}]`, `[DONE]`.
- **LLM Wrapper (`llm.js`)**: Unifies streaming and non-streaming calls across OpenAI (`openai`), Anthropic (`@anthropic-ai/sdk`), and Gemini (`@google/genai`), with `AbortSignal` cancellation and JSON mode.
- **Prompts (`prompts.js`)**: Short, scannable responses (`GLANCE` 3-line cap, `RECEIPTS` grounding).

**Mini Jarvis adaptation**: Use structured JSON tool calls (M8 format: `{"tool":"app.open","args":{"name":"Spotify"}}`, `app.close`, `vision.translate`, `vision.calculate`, `input.type`) over Gemini and Groq (`reqwest` streaming SSE in Rust), keeping prompts concise.

---

### 2.6 Config & Secrets Format (`companion/src/store.js`, `src/secrets.js`, `src/db.js`)
- **Settings**: `companion-settings.json` in `userData`, encrypted with Electron `safeStorage.encryptString()` (Windows DPAPI).
- **Secrets**: `secrets/<key>.enc` via `safeStorage`.
- **Database**: `sql.js` (WASM SQLite) for tasks, sessions, messages, preferences.

**Mini Jarvis adaptation**:
- API keys stored in **Windows Credential Manager** via the `keyring` crate (never plaintext config/logs/git).
- Non-secret config in `%APPDATA%/MiniJarvis/config.json` (or TOML).
- Models downloaded on first use to `%APPDATA%/MiniJarvis/models`.

---

## 3. Electron-to-Tauri Mapping

| `nus-companion` (Electron) | Mini Jarvis (Tauri 2 + Rust) | Notes |
|---|---|---|
| `BrowserWindow` (overlay/home) | `tauri::WebviewWindow` (`mascot`, `panel`, `overlay`) | Lazy create/destroy for `panel` & `overlay` |
| `win.setIgnoreMouseEvents(v, { forward: true })` | Not needed for `mascot` (tiny fixed window) | Eliminates full-screen hit-test overhead |
| `app.requestSingleInstanceLock()` | `tauri-plugin-single-instance` | First-party Tauri 2 plugin |
| `globalShortcut.register()` | `tauri-plugin-global-shortcut` | First-party Tauri 2 plugin |
| `Tray` | `tauri::tray::TrayIconBuilder` | Built-in Tauri 2 tray API |
| `app.setLoginItemSettings()` | `tauri-plugin-autostart` | First-party Tauri 2 plugin |
| `clipboard` | `tauri-plugin-clipboard-manager` | First-party Tauri 2 plugin |
| `safeStorage` | `keyring` crate (Windows Credential Manager) | OS-native secret store |
| `desktopCapturer` | `windows` crate (Windows Graphics Capture / DXGI / BitBlt) | Native Rust, no Chromium capture IPC |
| `hands.ps1` / `probe.ps1` (PowerShell sidecars) | `os_control` crate (`windows` Win32/UIA APIs) | Direct Rust calls, zero PowerShell startup cost |
| `sherpa-onnx-node` / `onnxruntime-node` | `whisper-rs` + `ort` + `cpal` | Native Rust, no Node N-API overhead |
| `contextBridge` (`window.nus` / `window.home`) | Tauri `invoke()` + `listen()` with per-window Capabilities | Strictly scoped permissions |

---

## 4. Reusable Frontend Code (`companion/renderer/` & `companion/home/`)

- **Directly reusable (pure HTML/CSS/Canvas/JS with no Electron imports)**:
  - `companion/renderer/knot3d.js`: Pure 2D `<canvas>` 3D-shaded glass trefoil mascot & unravelling thread math (`trefoilPoint`, `curvePoint`). Can be adapted directly into TypeScript for the `mascot` window.
  - `companion/renderer/styles.css`, `knot-look.css`, `pill.css`: Glassmorphic dark/light card styling, pill layouts, and CSS animations.
  - `companion/renderer/pcm-processor.js`: Web Audio `AudioWorklet` (though Mini Jarvis captures audio natively in Rust via `cpal`, avoiding WebView audio overhead).
- **Requires rewriting for Tauri IPC**:
  - `companion/renderer/renderer.js`, `surface.js`, `cues.js`, `knot-engine.js`, `pill.js`, `task-panel.js`: Replace `window.nus.*` calls with Tauri `invoke()` / `listen()`.
  - `companion/home/*`: Replace `window.home.*` calls if a settings/dashboard view is added later.
