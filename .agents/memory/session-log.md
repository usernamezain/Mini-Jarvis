# Session Log (append-only)

- **2026-12-06 (M0)**: Cloned `nus` (MIT) and `nus-companion` (Apache-2.0); wrote `docs/REFERENCE_ANALYSIS.md` and `docs/DECISIONS.md` (with Revision 1); scaffolded 5-crate Rust workspace + 3-window Vite TS frontend; ran 20-sentence `loqui-g2p` token spike; added `.github/workflows/ci.yml` + `release.yml` + `docs/MANUAL_CHECKS.md`; verified CI run `47603684359` green; created `.agents/` memory system.
- **2026-12-06 (M0-A3)**: Added `crates/ai/examples/g2p_spike.rs` (text normalizer + `loqui-g2p` + `ort` `load-dynamic` + Kokoro INT8); ran both CI jobs on `47606874348` (default 2m18s, all-features 8m39s, green); downloaded 20 WAVs to `spike-output/`; updated `ROADMAP.md` ledger for `M0-A1..M0-A8`.
- **2026-12-06 (M1)**: Implemented `config.json` (`core`), `rcWork` + DPI geometry (`os_control`), Frame 1 mascot UI (`mascot.html/css/ts` GPU `transform` slide/bob/blink), tray menu, `CommandOrControl+Shift+Space` hotkey, `mascot_ready` anti-flash show; CI run `47629881916` green (3m22s); measured `mini-jarvis.exe` (4.13 MB) idle tree = 308.01 MB WS / 127.54 MB Private (7 processes).
- **2026-12-06 (M2)**: Recorded Option A in `DECISIONS.md`; added `keyring` (`core`), `panel_window_bounds` (`os_control`), mockable `SseTransport` + Gemini/Groq SSE streaming (`ai`), lazy `panel` + 60s idle reaper + Rust `PanelState` (`main.rs`), Frame 2/7 UI (`panel.html/css/ts`); CI run `47631111578` green (5m1s, 8 tests passed, exe 5.85 MB).
- **2026-12-06 (M3)**: Fixed M2 issues (Gemini `gemini-3.5-flash-lite`, Groq `llama-3.1-8b-instant`, async `toggle_panel` off UI thread, custom scrollbars); implemented M3 (`capture_virtual_screen`, `crop_and_downscale_jpeg`, `capture://` URI scheme, `stream_vision`, Frame 4 overlay, Frame 5 result card); CI run `47641344942` green (4m3s, 10 tests passed, exe 5.72 MB); published to `dev-latest`.
- **2026-12-06 (M4)**: Implemented `SendInput` `KEYEVENTF_UNICODE` + UTF-16 surrogate pairs, `TokenElevation` + UIA `CurrentIsPassword` + self-PID guards, `Esc` batch cancel (`os_control`), non-activating Frame 8 `toast` window (`toast.html/css/ts`), `copy_text`/`type_text` (`main.rs`); CI run `47650960385` green (4m15s, 11 tests passed, exe 5.76 MB).
- **2026-12-06 (R1 STEP 1)**: Appended `R1-A1..R1-A8`, `R2-A1..R2-A6`, and `M2-A1`/`M2-A4`/`ORDER` corrections to `ROADMAP.md` (`git diff` additions-only); updated `DECISIONS.md`, `MANUAL_CHECKS.md` (10 dictation targets), and `.agents/memory/*`.

## 2026-12-06 — STEP 2 (R1 Interaction Rework)
- Implemented `R1-A1..R1-A8`:
  - `src/menu.html|css|ts` + `capabilities/menu.json`: lazy non-activating action menu (`Dictate`, `Ask`, `Do`, `Capture`, `Settings`) anchored to mascot, radius 12px, spring pop-in, closes on action/Esc/blur.
  - `src/listening.html|css|ts` + `capabilities/listening.json`: lazy non-activating 28-bar waveform (`listening` / `transcribing`), Esc cancels, mascot animates.
  - `src/settings.html|css|ts` + `capabilities/settings.json`: separate lazy Settings window (API keys, models, 5 configurable global shortcuts with conflict detection, dock edge, app allow-list), single scroll region, dark scrollbar.
  - `src/notes.html|css|ts` + `capabilities/notes.json`: minimal Notes fallback window for `FocusKind::NonEditable` / no-target dictation.
  - `src/panel.html|css|ts`: compact Ask bar + streaming result card, API keys removed, single scroll region, dark scrollbar.
  - `src-tauri/crates/core/src/lib.rs`: added `dictate_hotkey`, `ask_hotkey`, `do_hotkey`, `gemini_model`, `groq_model`, `app_allow_list`, `shortcut_conflicts()`.
  - `src-tauri/crates/os_control/src/lib.rs`: added `FocusKind`, `CapturedTarget`, `capture_target_before_ui()`, `is_target_still_valid()`, `apply_no_activate()`, `centered_window_bounds()`.
  - `src-tauri/src/main.rs`: wired `WS_EX_NOACTIVATE` on `mascot`/`menu`/`listening`/`toast`, target capture before UI, dynamic shortcuts, idle reaper for `panel`/`settings`/`notes`, stubbed dictation flow (`STUB_DICTATION_TEXT`).
- Verified: `npm run build` (864ms) + Windows CI run `47654446174` (`cargo clippy -- -D warnings` clean, 13 unit tests passed, `tauri build --no-bundle` succeeded). Uploaded `mini-jarvis.exe` to `dev-latest` release.

## 2026-12-06 — STEP 3 (M4 Typing Injection + Ask/Do Compact Popup)
- `src-tauri/crates/os_control/src/lib.rs`: added `type_into_window_with_delay` (`0..=100ms` per batch, `is_target_still_valid` check, `TokenElevation` check, `CurrentIsPassword` check, `Esc` cancel, UTF-16 surrogate pairs).
- `src-tauri/crates/core/src/lib.rs`: added `theme`, `typing_delay_ms`, `auto_speak_responses`, `kokoro_voice` to `AppConfig` + `sanitized()`.
- `src/panel.html|css|ts`: reshaped `Ask`/`Do` into compact `360x300` floating popup with no Settings gear button inside, glowing loading shimmer (`Thinking...`), and `Type` / `Copy` / `Speak (M7)` buttons on answers.
- `src/settings.html|ts`: added Theme, Typing Speed (`5ms`/`18ms`/`40ms`), and Kokoro-82M voice settings (`af_heart` etc., activates in M7).
- Verified: `npm run build` (483ms) + Windows CI run `47655735204` (`cargo clippy -- -D warnings` clean, 13 unit tests passed, `tauri build --no-bundle` succeeded). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-06 — STEPS 4, 5, 6 (M6 Whisper STT + R2 Notes + M7 Kokoro-82M TTS)
- **M6 (Whisper STT)**:
  - `src-tauri/crates/audio/src/lib.rs`: `MicRecorder` (cpal WASAPI input), `resample_to_16k_mono`, `trim_silence_vad`.
  - `src-tauri/crates/ai/src/local_models.rs`: `WhisperSttEngine` (`whisper-rs`, `ggml-base.en.bin` auto-download + idle unload).
  - `src-tauri/src/main.rs`: wired real mic capture -> VAD -> Whisper transcription into `trigger_dictate` (`R1-A5` routing).
- **R2 (Rich Notes Window)**:
  - `src/notes.html|css|ts`: rich `contenteditable` toolbar (Bold, Italic, Underline, Inline code, Bullet/Numbered list, Quote, Code block, Font size `A-`/`A+`, Font family, **Mirror dimension** `scale(-1, -1)`, **Play** via Kokoro-82M), DOM sanitizer, autosave to `%APPDATA%/MiniJarvis/notes/notes.json`, recent-notes selector, Copy Rich, Copy Plain, Send to App, Clear + Undo.
- **M7 (Kokoro-82M TTS)**:
  - `src-tauri/crates/ai/src/local_models.rs`: `KokoroTtsEngine` (`ort` + `loqui-g2p` + `kokoro_vocab.json`, sentence chunking, text normalizer).
  - `src-tauri/crates/audio/src/lib.rs`: `play_pcm_24k_mono` with instant cancel support.
  - `src-tauri/src/main.rs` + `src/panel.html|ts` + `src/settings.html|ts`: `speak_text`, `stop_speaking`, `download_local_models`, `auto_speak_responses`, idle model unload.
- Verified on Windows CI run `47658091016` (`cargo clippy -- -D warnings` clean, 17 unit tests passed, `tauri build --no-bundle` succeeded). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-06 — STEP 2 (S1 Live Streaming Dictation)
- Added `sherpa-onnx = "2.0.3"` (Apache-2.0) under `streaming-stt` feature in `crates/ai`, disabled `whisper-rs` (`stt`) in main binary to avoid MSVC `/MD` vs `/MT` CRT mismatch.
- Implemented `StreamingCommitter` (stable 2-decode prefix commit, tail flush on endpoint/stop) + `StreamingSttEngine` (`csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17` int8) in `crates/ai/src/local_models.rs`.
- Added `MicRecorder::take_new_16k_mono()` in `crates/audio/src/lib.rs` and `accurate_dictation_mode` in `crates/core/src/lib.rs` + `src/settings.html|ts`.
- Updated `src/listening.html|css|ts` to display live decoded words, target app name, and `1st word <ms>` latency with zero `"transcribing"` wait state.
- Verified on Windows CI run `47672839581` (`eae5a85`, `5m45s`, 18 unit tests passed, clippy clean). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-07 — STEP 3 (P1 Answer Popup, Markdown & Pokey Mascot States)
- `src-tauri/crates/os_control/src/lib.rs`: added `anchored_popup_bounds()` + unit test clamping capture-anchored popups inside monitor work area.
- `src-tauri/crates/ai/src/lib.rs`: added `POKEY_SYSTEM_PROMPT` (`system_instruction` in Gemini requests) and completed Groq removal in `ai` tests.
- `src/mascot.ts|css`: added `"mascot:state"` (`idle`, `hover`, `listening`, `thinking`, `speaking`, `success`, `error`) using CSS `transform` and `opacity` only (`1.2s` eye-scan + ring pulse for `thinking`).
- `src/panel.html|css|ts`: draggable header (`data-tauri-drag-region`), `380ms` spring pop-in + `200ms` reverse close, `renderMarkdownSafe()` (escape-first, headings/lists/code/bold/italic so `##` never shows), `stripMarkdown()` for Copy/Type, and `Pokey` naming.
- `src-tauri/src/main.rs`: capture answers anchor near selected region (`non_activating`), mascot states emitted on chat/vision/TTS lifecycle, tray updated to `Pokey`.
- Verified on Windows CI run `47781845656` (`7d11478`, `14m20s`, 18 unit tests passed, clippy clean). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-07 — STEP 4 (M5-A6 / M5-A7 App Open & Close Rework)
- Added `Win32_UI_Shell` to `src-tauri/Cargo.toml` and `auto_close_allowed_apps` to `AppConfig`.
- Created `src-tauri/crates/os_control/src/app_control.rs`: `index_installed_apps()`, `resolve_app_matches()`, `open_app_by_name()` (focuses existing running window first, else launches via `ShellExecuteW`), `is_protected_process()`, `resolve_close_target()`, `close_app_graceful()` (`WM_CLOSE` only), plus 2 unit tests.
- Created `src/confirm.html|css|ts` + `capabilities/confirm.json`: non-activating confirmation popup (`Close <App>?` + per-app `"Always allow"` checkbox).
- Wired `open_app`, `request_close_app`, `confirm_ready`, `confirm_close_app`, `cancel_close_app`, `list_installed_apps` in `src-tauri/src/main.rs` (including `"new note"` -> Pokey Notes).
- Verified on Windows CI run `47791641747` (`5ba597f`, `4m59s`, 20 unit tests passed, clippy clean). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-07 — STEP 5 (M8-A6 Tool Calling + compose.write)
- `src-tauri/crates/ai/src/lib.rs`: added `AgentToolCall` (`AppOpen`, `AppClose`, `ComposeWrite`, `Reply`), `parse_tool_response()`, `run_do_command()` with Gemini `function_declarations`, plus `MockTransport` unit test.
- `src/panel.ts`: wired `"panel:mode"` `"do"` -> `execute_do_command`.
- `src-tauri/src/main.rs`: added `execute_do_command` routing `app_open` (`open_app_internal`), `app_close` (`request_close_app_internal`), and `compose_write` (types draft into captured field or opens Pokey Notes; never presses Send).
- Verified on Windows CI run `47794910988` (`db8f932`, `3m8s`, 21 unit tests passed, clippy clean). Uploaded `mini-jarvis.exe` to `dev-latest`.

## 2026-12-07 — STEP 6 (W1 Opt-in Local "Hey Pokey" Wake Word)
- `src-tauri/crates/core/src/lib.rs`: added `wake_word_enabled: bool` (default `false`) to `AppConfig`.
- `src-tauri/crates/ai/src/local_models.rs`: added `WakeWordEngine` (`sherpa_onnx::KeywordSpotter`, `kws-gigaspeech-3.3m` int8), `compile_bpe_keyword()`, and unit test (`22 passed` total workspace).
- `src/mascot.html|css|ts`: added visible green `.mic-ind` indicator and `"mascot:wake-armed"` listener.
- `src/settings.html|ts`: added `Wake word ("Hey Pokey", local)` opt-in checkbox (default OFF).
- `src-tauri/src/main.rs`: added `spawn_wake_word_loop` (local mic stream when armed, `capture_target_before_ui()`, streaming STT until silence endpoint, `execute_do_command_internal`, visible indicator).
- Updated `docs/DECISIONS.md` (`1q`), `ROADMAP.md` (`W1 | DONE`), and `docs/MANUAL_CHECKS.md` (`W1-01..W1-03`).
- Verified on Windows CI run `47796614638` (`204e347`, `3m24s`, `cargo clippy -- -D warnings` clean, 22 unit tests passed, `tauri build --no-bundle` succeeded). Uploaded `mini-jarvis.exe` to `dev-latest`.
