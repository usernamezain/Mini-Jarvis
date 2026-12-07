# Architecture & Technical Decisions (`Mini Jarvis`)

This document records the core technical decisions for Mini Jarvis, a lightweight Windows 10/11 x64 desktop overlay assistant built on **Tauri 2** (not up for re-evaluation).

---

## 1. Frontend Framework & Dependencies

### Choice: **Vanilla TypeScript + Vite**
- **Rejected**: React, Vue, Angular, Tailwind/UI component libraries, and even Svelte/Solid for the initial build.
- **Reasoning**:
  - Mini Jarvis has three minimal windows (`mascot`: a tiny canvas/SVG edge widget; `panel`: a compact chat/command bar + key setup; `overlay`: a fullscreen transparent drag-rectangle).
  - Keeping the frontend in vanilla TypeScript with zero framework runtime minimizes JS bundle size, WebView2 parse/eval time, and renderer heap memory (critical for staying under the 150 MB total process-tree target).
  - `nus-companion`'s reusable UI assets (`knot3d.js` 2D canvas rendering and glassmorphic CSS) are already vanilla JS/CSS and port cleanly to TypeScript.

### npm Dependency Justification
| Package | Kind | Justification |
|---|---|---|
| `@tauri-apps/api` | Runtime | Official Tauri 2 IPC (`invoke`, `listen`, `emit`, window APIs). Required for Rust <-> WebView2 communication. |
| `typescript` | Dev | Static type checking for IPC payloads, state, and canvas/DOM code. Zero runtime footprint. |
| `vite` | Dev | Fast ESM bundler with multi-entry HTML support (`mascot.html`, `panel.html`, `overlay.html`). Zero runtime footprint. |
| `@tauri-apps/cli` | Dev | Official Tauri 2 dev runner and NSIS/MSI bundler. |

No other npm packages are installed. All networking, audio, ML inference, and OS control live in Rust.

---

## 2. Window Strategy & Slide Animation

### Three-Window Lazy Lifecycle
1. **`mascot`** (always alive, tiny fixed size e.g. `88×88` logical px):
   - `decorations: false`, `transparent: true`, `alwaysOnTop: true`, `skipTaskbar: true`, `shadow: false`.
   - Half-docked at a configurable screen edge (default: right edge, vertically centered or user-configured).
2. **`panel`** (created lazily on first click/hotkey, destroyed after idle timeout):
   - `decorations: false`, `transparent: true`, `alwaysOnTop: true`, `skipTaskbar: true`.
   - **Destroy vs. Hide**: Destroying the `WebviewWindow` tears down its WebView2 renderer child process, reclaiming ~40–80 MB of RAM when idle; `hide()` keeps the renderer process alive. Both will be measured and recorded in M1/M2.
3. **`overlay`** (created per region-capture hotkey, destroyed immediately on selection or `Esc`):
   - Fullscreen transparent borderless window covering the target monitor/virtual screen for drag-rectangle selection.

### Slide Animation Decision (Architecture Rule 7)
- **Choice**: **CSS `transform` + `opacity` animation inside a fixed-size transparent window**, rather than moving the OS window position (`SetWindowPos` / `set_position`) from Rust on every animation frame.
- **Reasoning**:
  - Moving a layered, transparent WebView2 window at 60–120 Hz via `SetWindowPos` on Windows 10/11 causes DWM composition synchronization stalls, WebView2 surface reallocation, and visible flicker/jitter when crossing or sitting near mixed-DPI multi-monitor boundaries (`WM_DPICHANGED`).
  - Keeping `mascot` at a fixed logical size and animating the mascot element inward/outward with GPU-composited CSS `transform: translate3d(...)` produces zero `SetWindowPos` calls during animation, zero mixed-DPI flicker, and ~0% CPU when idle.
  - When `mascot` is clicked, it slides inward via CSS while Rust lazily spawns/positions `panel` adjacent to the docked edge (respecting monitor work area, taskbar position, and DPI scale).

---

## 3. Speech-to-Text (Whisper)

- **Binding**: **`whisper-rs` (`0.16.x`)** wrapping `whisper.cpp`.
- **Audio Capture**: **`cpal` (`0.18.x`)** using Windows WASAPI input stream on a dedicated audio thread, feeding a lock-free ring buffer.
- **Triggering**: Push-to-talk global hotkey + lightweight Rust energy/zero-crossing VAD.
- **Model Lifecycle**: Quantized `ggml-base.en-q5_1.bin` (or `small`) downloaded on first use to `%APPDATA%/MiniJarvis/models/`, lazy-loaded into `Option<WhisperContext>`, and dropped after an idle timeout to keep idle memory under 150 MB.

---

## 4. Text-to-Speech (Kokoro-82M) & Phonemizer

### Kokoro Runtime Evaluation
- **Evaluated Rust crates**: `kokorox`, `kokoroxide`, `kokoro-tts`, `loqui_kokoro`, `tts-rs` (all wrap `ort` + `ndarray` + style vector lookup on `kokoro-v1.0.onnx` + `voices-v1.0.bin`).
- **Choice**: **`ort` (`2.0.0-rc.x`) + `ndarray` directly inside our `ai` crate** (following the minimal inference loop of `kokorox`/`kokoro-tts`).
- **Reasoning**: Existing crates pull in CLI/server dependencies or pin conflicting `ort` versions. Calling `ort` directly keeps binary size under 15 MB, pins a single ONNX Runtime version, and gives us full control over lazy loading, idle unloading, chunked streaming playback via `cpal`, and immediate interruption on new user input.

### Phonemizer Dependency & Licensing / Packaging Impact
- **The Problem**: Kokoro-82M consumes IPA phoneme tokens. Standard pipelines (`misaki` + `espeak-ng`) rely on **`espeak-ng`**, which is licensed under **GPL-3.0-or-later**.
- **Impact**:
  - Linking `libespeak-ng` (statically or via FFI DLL) into the Rust binary subjects the distributed binary to GPL-3.0 copyleft requirements and adds native C build/packaging complexity on Windows.
- **Decision**:
  - **Primary (M7)**: Use a **pure-Rust English G2P** (Misaki-lean rule + compact CMUdict-derived lexicon, MIT/Apache-2.0) inside the `ai` crate. Zero external C libraries, zero GPL contamination, zero subprocess spawn latency, and permissive licensing.
  - **Optional Future Fallback**: If non-English Kokoro voices are needed later, invoke a user-installed or first-run-downloaded `espeak-ng.exe` as an isolated **out-of-process** CLI worker over stdin/stdout (avoiding GPL linkage into the Rust binary).

---

## 5. Rust Workspace Crate Split & Key Dependencies

The `src-tauri` workspace is split into focused crates to enforce separation of concerns and fast incremental builds:
- `core`: Config (`%APPDATA%/MiniJarvis/config.json`), Windows Credential Manager (`keyring`), model download/idle-lifecycle manager, shared error & event types.
- `audio`: `cpal` WASAPI capture/playback, ring buffer, VAD, audio chunking.
- `ai`: Gemini & Groq streaming HTTP clients (`reqwest`), Whisper STT (`whisper-rs`), Kokoro TTS (`ort` + pure-Rust G2P), tool-call parser.
- `os_control`: `windows` crate Win32/UIA wrappers for monitor/DPI/taskbar geometry, screen region capture, `SendInput` (`KEYEVENTF_UNICODE`) typing injection + elevation check, and allow-listed app open/close (`WM_CLOSE`).
- `src-tauri` (app binary crate): Tauri 2 setup, tray, first-party plugins (`global-shortcut`, `single-instance`, `autostart`, `clipboard-manager`), lazy window lifecycle, and thin `#[tauri::command]` handlers.

---

## M0 Revision 1 (Design & Dependency Clarifications)

### 1a. Mascot Window Geometry & Multi-Monitor Behavior
- **Window & Clipping**: The `mascot` window sits **fully inside** the target monitor's work area (`rcWork`), flush against the configured edge (default: right edge). The `60×60` mascot art is positioned with CSS `right: -30px` so half of it is clipped by the `mascot` window bounds (not by positioning the OS window off-screen).
- **Window Size**: Sized to accommodate both the slide-out travel (`right: 22px`) and the adjacent speech bubble (`~260×140` logical px overall), with `transparent: true` and `shadow: false`.
- **Multi-Monitor & Mixed DPI**: Rust queries `MonitorFromPoint` / `EnumDisplayMonitors` + `GetMonitorInfoW` (`MONITORINFOEXW.rcWork`) and `GetDpiForMonitor` to convert physical `rcWork` coordinates into logical coordinates for the active monitor, re-anchoring on `WM_DISPLAYCHANGE` and taskbar edge/autohide changes so the mascot never straddles a monitor seam or sits behind the taskbar.

### 1b. UI Source of Truth & Reference Repo Licenses
- **UI Tokens**: `knot3d.js` and `nus-companion`'s glassmorphic CSS are **removed** from the reuse plan. All frontend UI follows `mini-jarvis-ui-board.html` tokens:
  - Radii: `12px` default (`--r`), `10px` small controls (`--rs`), `14px` frames/dialogs (`--rl`); **no pill shapes anywhere**.
  - Palette: surfaces `#0a0a0d`, `#131318`, `#1c1c23`; borders `#2b2b34`; text `#ececf2` / `#8d8d9b`; accent `#8fa6ff` (`#c3cfff` hover); success `#6fe3a1`; danger `#ff8a7a`.
  - Motion: `cubic-bezier(.34,1.56,.64,1)` for pops/slides, `cubic-bezier(.22,1,.36,1)` for fades, 18px stroke-`1.8` round-cap icons, honoring `prefers-reduced-motion`.
- **Reference Licenses**:
  - `Potlakai/nus`: **MIT License** (Copyright (c) 2026 Pranav Desu).
  - `potlakai/nus-companion`: **Apache License, Version 2.0**.

### 1c. Typing Toast Window Strategy
- **Decision**: **Own lightweight lazy `toast` window** (`decorations: false`, `transparent: true`, `alwaysOnTop: true`, `skipTaskbar: true`, `focusable: false` / `WS_EX_NOACTIVATE`), created on typing-injection start and destroyed on completion/`Esc`.
- **Reasoning**: Typing injection targets a focused third-party app; reusing/showing `panel` risks stealing focus from the target input field, whereas a non-activating `toast` window displays the 70ms/char preview, progress bar, and `Esc` cancel keycap without disturbing `GetForegroundWindow()`.

### 1d. Push-to-Talk Hotkey
- **Decision**: **`Ctrl+Alt` modifier chord** (hold-to-talk, matching `nus-companion`'s `ptt-chord` pattern), never bare `Space`.
- **Reasoning**: Bare `Space` collides with text entry across all apps; a modifier chord is safe globally and easy to release.

### 1e. Panel State Ownership & Rehydration
- All chat messages, active LLM provider (`gemini` / `groq`), streaming state, and key-configured flags live in Rust (`tauri::State`). When `panel` is destroyed after idle and recreated on next open, it calls `invoke("get_panel_state")` on mount to rehydrate UI state.

### 1f. Cargo Feature Gating for ML Crates
- `whisper-rs` (`stt` feature) and `ort` (`tts` feature) in `mini-jarvis-ai`, and `cpal` (`audio-io` feature) in `mini-jarvis-audio`, are **optional dependencies off by default** until M6/M7 so M0–M5 builds remain fast and lean.

### 1g. Kokoro ONNX Variant, Sizes & Binary Budget
- **Model Variant**: `kokoro-v1.0.int8.onnx` (**~109–114 MB**) + `voices-v1.0.bin` (downloaded on first use to `%APPDATA%/MiniJarvis/models/`). (For reference: `fp16` is ~156–164 MB, `fp32` is ~326 MB.)
- **Runtime DLL**: `onnxruntime.dll` (Windows x64 CPU, v1.20–1.23) is **~11–14 MB**.
- **Binary Size Budget (`< 15 MB`)**: Applies to `mini-jarvis.exe` (excluding downloaded models and WebView2 evergreen runtime). To keep the distributed installer/exe under 15 MB, `ort` will use dynamic loading (`load-dynamic`) with `onnxruntime.dll` downloaded alongside the Kokoro model to `%APPDATA%/MiniJarvis/models/` on first TTS use rather than statically linking or bundling the DLL in the base binary.

### 1h. Existing Kokoro Rust Crates — Rejection Evidence
- **`kokorox` (`0.1.5`)**: Depends on `espeak-rs ^0.1.9` (pulling in GPL-3.0 `espeak-ng` C bindings), `jpreprocess ^0.12.0` (Japanese), `mp3lame-encoder`, `hf-hub`, and pins `ort ^2.0.0-rc.10`.
- **`kokoroxide` (`0.1.5`)**: Pins legacy `ort ^1.16` (incompatible with `ort 2.0`), requires `clang-sys ^1.8` + `espeak-ng` C linkage, and pulls in CLI/audio deps (`clap`, `rodio`).
- **`kokoro-tts` (`0.3.3`)**: Pulls in Chinese/CJK tokenizer crates (`jieba-rs ^0.10.1`, `pinyin ^0.11.0`, `chinese-number ^0.7.8`) plus `voxudio ^0.6.3` and pins `ort ^2.0.0-rc.12`.
- **`loqui-kokoro` (`0.4.0`)**: Hard-pins `ort =2.0.0-rc.13` with an exact `=` constraint, preventing workspace `ort` upgrades, though its companion `loqui-g2p` crate is a strong GPL-free English G2P candidate (evaluated in the M0 G2P spike).
- **`tts-rs`**: Has no published release on crates.io (`crate tts-rs does not have a version 0.0.0` returned by the crates.io API).

### 1i. Mascot Idle Memory Budget (M1 Decision)
- **Decision (Option A)**: Keep the WebView2 `mascot` window (`127.54 MB` total private commit across `mini-jarvis.exe` + 6 `msedgewebview2.exe` children; `308.01 MB` shared working set) rather than rewriting the mascot as a native Win32 layered window.
- **Reasoning**: Private commit (`127.54 MB`) is under 150 MB, and keeping a single WebView2 renderer stack avoids maintaining a separate Direct2D/GDI animation path while `panel` and `overlay` remain lazily created and destroyed.

### 1j. Windows Screen Capture API & Fallback (M3 / D6)
- **Primary**: Win32 GDI `BitBlt` (`SRCCOPY`) from the virtual desktop DC (`GetDC(None)`) across `(SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)` into a 32-bit top-down `DIBSection`.
- **Reasoning**: Captures all monitors in one synchronous call (< 30 ms) *before* creating `overlay`, works identically on Windows 10 and Windows 11, and aligns 1:1 with virtual-screen physical pixels on mixed-DPI setups.
- **Fallback / IPC**: `overlay` renders the frozen desktop via a custom `capture://localhost/screen.bmp` URI scheme backed by Rust memory (zero base64 IPC, zero disk writes). Cropping and downscaling (max 1280 px) happen in Rust via the `image` crate before any vision API call.
- **Gemini & Groq Models (M2 Update)**: Gemini uses `gemini-3.5-flash-lite`; Groq uses `llama-3.1-8b-instant` (for text) and `meta-llama/llama-4-scout-17b-16e-instruct` (for vision, falling back cleanly if unavailable).

---

## R1 & R2 Interaction Rework Decisions

### 1k. Mascot Action Menu & Compact Ask Model (`R1-A1`, `R1-A6`, `R1-A7`, `R1-A8`)
- **Mascot Click**: Opens a tiny lazy `menu` window (`Dictate`, `Ask`, `Do`, plus `Settings` link) anchored beside the mascot (`12px` radius, spring pop-in), closing on action, `Esc`, or focus loss. No large panel opens on mascot click.
- **Ask Window**: Compact ask bar + streaming answer card (board frames 2 and 5) with Rust-owned chat history.
- **Settings Window**: Separate lazy `settings` window (board frame 7) for API keys, models, shortcuts, dock edge, and app allow-list, opened from tray or mascot menu.
- **UI Defect Rules (`R1-A8`)**: Maximum one scroll region per window, styled dark scrollbar, no clipped bottom controls at 100%, 125%, 150%, or 200% DPI scaling.

### 1l. Global Shortcut Defaults & Conflict Detection (`R1-A2`)
- **Defaults** (all configurable in `config.json` and `Settings`, checked for collisions before registration):
  - Toggle mascot menu: `CommandOrControl+Shift+Space`
  - Dictate (direct): `CommandOrControl+Alt+D` (or hold `Ctrl+Alt` chord for push-to-talk)
  - Ask (direct): `CommandOrControl+Shift+A`
  - Do (direct): `CommandOrControl+Shift+K`
  - Capture region (direct): `CommandOrControl+Shift+S`

### 1m. No-Activation Target Capture & Dictation Routing (`R1-A3`, `R1-A5`)
- **No-Activation**: `mascot`, `menu`, `listening`, and `toast` windows use `focusable: false` / `WS_EX_NOACTIVATE` so they never steal foreground focus.
- **Target Capture**: At trigger time (before any window appears), Rust captures `(foreground_hwnd, UIA_focused_element)`. Before typing, Rust re-verifies the foreground HWND still matches; if it closed or changed, typing aborts with a clear message.
- **Dictation Routing Rule**:
  1. Password field (`CurrentIsPassword`) -> refuse with a clear message.
  2. Editable field focused -> inject text via `SendInput` (`KEYEVENTF_UNICODE`).
  3. No editable field focused -> open `Notes` window with the text inserted at the caret.
  4. Detection uncertain -> type into the captured target and log a diagnostic warning (never log transcript text).

### 1n. Notes Window (`R2-A1`..`R2-A6`)
- **Editor**: Activatable `notes` window built on `contenteditable` with a small HTML sanitizer in vanilla TypeScript (no rich-text npm library).
- **Persistence**: Autosaved on every change to `%APPDATA%/MiniJarvis/notes/` with a recent-notes list; notes never vanish on blur, capture, or restart.
- **Pending Control**: `"mirror dimension"` in the toolbar reference was clarified by the user: a toggle that inverts/rotates the Notes editor writing (`transform: scale(-1, -1)` — opposite horizontal & vertical position and 180-degree rotation).
- **Plan Order**: `R1, M4, M6, R2, M3, M5, M7, M8, M9`.


### 1o. Compact Ask/Do Floating Popup & Configurable Typing/Theme (`2026-12-06`)
- **Decision**: `Ask`, `Do`, and `Dictate` never open the large main/settings window; `Ask` and `Do` open a compact floating popup (`360x260` logical) with a nice loading shimmer and streaming answer card, matching the lightweight feel of the `listening` popup.
- **Settings Separation**: Theme (`dark`, `midnight`, `oled`), typing speed (`typing_delay_ms`, default `18ms`, range `0..=100ms`), Kokoro-82M auto-speak toggle (`auto_speak_responses`, wired to audio in M7), API keys, models, shortcuts, dock edge, and app allow-list live exclusively in the separate `Settings` window.

### 1p. Live Streaming Dictation Engine (`S1-A2`, `2026-12-06`)
- **Decision**: Chose **`sherpa-onnx` (`2.0.3`, Apache-2.0)** with `csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17` (`int8` encoder/joiner) for live word-by-word dictation (`S1-A1..S1-A4`), keeping `whisper-rs` as optional **Accurate mode** (`S1-A5`).
- **Commit Policy (`S1-A3`)**: `StreamingCommitter` types only words stable across 2 consecutive decodes (never backspacing or rewriting committed text) and flushes the tail immediately on endpoint/stop.
- **Single-Runtime Synergy (RULE 4)**: `sherpa-onnx` can also serve `"Hey Pokey"` keyword spotting (`W1`) and Kokoro-82M TTS on a single ONNX Runtime.

### 1q. Opt-in Local Wake Word "Hey Pokey" (`W1-A1`, `W1-A2`, `2026-12-07`)
- **Decision**: Selected **`sherpa-onnx` `KeywordSpotter`** (`sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01`, **Apache-2.0**, `num_threads = 1`) over openWakeWord (separate ONNX copy) and Porcupine (commercial access-key restrictions).
- **Single Runtime**: Shares the same `sherpa-onnx 2.0.3` dependency as `StreamingSttEngine` (`S1`).
- **Privacy & Indicator**: Default `OFF` (`wake_word_enabled: false`). When enabled, displays a visible green mic indicator (`.mic-ind`) on Pokey's mascot, never stores or uploads audio, endpoints on silence via `StreamingSttEngine`, and runs voice-triggered commands through `execute_do_command` (`voice_triggered = true` so `app_close` confirms by default).
- **Idle CPU / False-Accept Benchmark**: To be measured on `i5-7300U` once `kws-gigaspeech-3.3m` models are placed in `%APPDATA%/MiniJarvis/models/kws-gigaspeech-3.3m/`.
