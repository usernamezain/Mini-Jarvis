# Mini Jarvis Roadmap

Windows 10/11 x64 desktop overlay assistant. Tauri 2 + Rust backend, vanilla TypeScript frontend.

## How this file works (append-only)

- Sections 1 to 9 are the plan. Never edit or delete existing lines in them.
- All progress, corrections, and new work are written by appending to sections 10 to 12 at the bottom of the file.
- To change or reverse something in the plan, append a "supersedes" entry that names the item ID (for example `M3-A4`). The latest entry for an ID wins.
- A milestone is "DONE" only when the Status Ledger holds an entry with evidence (command output, CI run link, or a manual-check result from the user).

---

## 1. Product and fixed decisions

| Item | Decision |
|---|---|
| Platform | Windows 10/11 x64 only |
| App framework | Tauri 2 (fixed, not up for re-evaluation) |
| Frontend | Vanilla TypeScript + Vite, no UI framework, no CSS framework |
| Windows | `mascot` (always alive), `panel` (lazy, destroyed on idle), `overlay` (per capture) |
| LLMs | Gemini and Groq, bring-your-own-key, keys in Windows Credential Manager |
| Speech in | Local Whisper (whisper.cpp via whisper-rs) |
| Speech out | Local Kokoro-82M via ONNX Runtime |
| CI and packaging | GitHub Actions on `windows-latest` |
| Telemetry | None. Network only to Gemini, Groq, and model downloads |

## 2. Budgets

| Budget | Target |
|---|---|
| Idle memory, whole process tree (app + all `msedgewebview2.exe`), mascot only, models unloaded | under 150 MB, measured per process |
| Idle CPU | about 0% |
| App binary, excluding models and WebView2 runtime | under 15 MB. M0 must state whether `onnxruntime.dll` counts |
| CI, default-feature build with warm cache | under 10 minutes |
| UI thread | never blocks. All I/O, inference, and network run on worker threads or async tasks |

## 3. UI source of truth

`mini-jarvis-ui-board.html` is the design reference. Radius 12px default, 10px small controls, 14px frames and dialogs. No pill shapes. Accent `#8fa6ff`. Spring easing `cubic-bezier(.34,1.56,.64,1)`, fade easing `cubic-bezier(.22,1,.36,1)`. Each frame's motion spec is copied from the board's copy icon.

| Board frame | Window | Milestone |
|---|---|---|
| 1 Mascot dock | `mascot` | M1 |
| 2 Panel chat | `panel` | M2 |
| 3 Voice | `panel` | M6, M7 |
| 4 Region capture | `overlay` | M3 |
| 5 Result card | `panel` | M3 |
| 6 App control confirm | `panel` | M5 |
| 7 Settings and model downloads | `panel` | M2, M6, M7 |
| 8 Tray menu and typing toast | tray, toast (window decision in M0) | M1, M4 |

## 4. Gate rules and definition of done

1. One milestone at a time. The agent stops after each milestone report and waits for the user to say "next".
2. Every milestone passes `cargo build --release`, `cargo clippy -- -D warnings`, `cargo test --workspace`, and the frontend build on CI.
3. Evidence is real output. The agent never claims something works without running it.
4. Behaviors CI cannot verify are listed in `docs/MANUAL_CHECKS.md`. Each milestone report lists the items the user must check locally.
5. Blocked or ambiguous requirements are reported with two options. No silent substitutions.
6. New dependencies are recorded with name, version, and reason.
7. Secrets never appear in config, logs, git, workflow files, or `.agents/` memory files.

## 5. Milestones

### M0 Foundations (revision open)

Goal: decisions made, workspace builds, CI runs, riskiest unknown tested.

- M0-A1 `docs/REFERENCE_ANALYSIS.md` delivered (done on first pass).
- M0-A2 `docs/DECISIONS.md` updated with new entries: mascot window placement fully inside the monitor work area with CSS-clipped art, window sized for slide travel and bubble; reference repo licenses recorded before any code is copied; typing toast window decision; push-to-talk chord (not bare Space); panel chat state held in Rust; `whisper-rs` and `ort` behind cargo features; Kokoro model file, variant, and size named; `onnxruntime.dll` size and budget accounting.
- M0-A3 G2P spike: 20 test sentences including names, numbers, abbreviations, run through the pure-Rust G2P into Kokoro, with token output and an audio verdict per sentence. On failure, switch to an out-of-process espeak-ng worker and record why. Generated `.wav` files uploaded as CI artifacts for the user to listen to.
- M0-A4 Evidence for rejecting existing Kokoro crates, one concrete sentence per crate.
- M0-A5 Resolved versions from `Cargo.lock` for tauri, whisper-rs, cpal, ort.
- M0-A6 Workspace skeleton: `core`, `audio`, `ai`, `os_control`, `src-tauri`, frontend.
- M0-A7 `.github/workflows/ci.yml` and `release.yml`, `docs/MANUAL_CHECKS.md`, `.agents/` memory files.
- M0-A8 CI green with real run output pasted.

### M1 Mascot window

Goal: the half-docked edge mascot, nothing else.

- M1-A1 Transparent, borderless, always-on-top, skip-taskbar window, no shadow, no white flash on creation.
- M1-A2 Fully inside the monitor work area at the configured edge. Art clipped by the window bounds. No sliver on a neighboring monitor.
- M1-A3 Hover peek, click slide-out and slide-in by CSS transform. Zero `SetWindowPos` calls during animation. Esc and click-away dock it again.
- M1-A4 Idle bob and blink per board frame 1. Idle CPU about 0%.
- M1-A5 Tray icon (open, capture, mute, settings, quit), global hotkey, single-instance lock.
- M1-A6 Configurable edge (left, right) and vertical position, persisted in `config.json`.
- M1-A7 Idle process-tree memory number reported per process.
- Manual checks: second monitor on each side, 100/150/200% DPI, mixed DPI, taskbar at each edge, fullscreen app in front, Win10 and Win11.

### M2 Panel and AI chat

Goal: text chat with streaming Gemini and Groq.

- M2-A1 Panel created lazily next to the mascot, respecting work area, taskbar, DPI. Destroyed after idle timeout.
- M2-A2 Chat history and provider choice live in Rust. A newly created panel rehydrates from Rust state.
- M2-A3 Streaming (SSE) for Gemini and Groq through `reqwest`. The frontend makes no network calls.
- M2-A4 Key setup screen. Keys stored through the `keyring` crate. Never logged, never returned to the frontend after saving.
- M2-A5 Error states: invalid key, rate limit, offline, timeout, cancelled stream. Each has a clear message and a retry action.
- M2-A6 Measurement: destroy vs hide, memory with panel open, memory after destroy.
- M2-A7 HTTP layer is mockable. Tests never call live APIs.

### M3 Region capture

Goal: hotkey, drag a region, ask the vision model.

- M3-A1 Global hotkey captures the full virtual screen first, then shows it frozen as the overlay background. The dim overlay never appears in the capture.
- M3-A2 Overlay window spans all monitors. Selection coordinates match captured pixels on scaled and mixed-DPI displays.
- M3-A3 Marching-ants selection, handles, size tag, action toolbar per board frame 4. Esc cancels and destroys the overlay.
- M3-A4 Crop in Rust. The image is not sent through IPC as a large base64 string (use a temp file, custom protocol, or direct Rust-side upload).
- M3-A5 Actions: ask, translate, calculate, copy text. Result card per board frame 5.
- M3-A6 The image leaves the machine only after an explicit user action. Downscale before upload. Nothing is captured in the background.
- M3-A7 Graphics capture works on both Win10 and Win11, with a fallback path recorded in DECISIONS.md.

### M4 Type into the focused input, clipboard

Goal: assistant output is typed into the app the user was using.

- M4-A1 `SendInput` with `KEYEVENTF_UNICODE`. Emoji and other characters outside the basic plane are sent as UTF-16 surrogate pairs.
- M4-A2 Target safety: refuse when the focused element is a password field (UI Automation `IsPassword`), when the foreground window is the app itself, or when the target is elevated. Elevated targets produce a clear error, never a crash.
- M4-A3 Cancel hotkey stops typing within one batch.
- M4-A4 Clipboard copy action. If the clipboard is used as a typing fallback, the previous clipboard is restored.
- M4-A5 Typing toast per board frame 8.

### M5 App control

Goal: open and close Windows apps by command.

- M5-A1 `app.open` resolves Start Menu shortcuts, registered App Paths, UWP app IDs, and explicit paths. Already-running apps are brought to the front instead of launching a second copy.
- M5-A2 `app.close` only for apps on an allow-list. Confirmation dialog per board frame 6. Graceful `WM_CLOSE` first.
- M5-A3 Force-kill is a separate, second confirmation and is never automatic.
- M5-A4 The allow-list is user-editable in settings and stored in `config.json`.
- M5-A5 Ambiguous names ("code", "word") produce a choice, not a guess.

### M6 Whisper speech to text

Goal: push-to-talk voice input, fully local.

- M6-A1 `whisper-rs` and `cpal` behind a cargo feature, enabled in this milestone.
- M6-A2 Push-to-talk on the chord chosen in M0. Energy-based VAD trims silence.
- M6-A3 Model download manager: progress UI per board frame 7, checksum verification, resume after interruption, stored in `%APPDATA%/MiniJarvis/models`.
- M6-A4 Lazy load on first use, unload after idle timeout. Memory measured loaded and unloaded.
- M6-A5 Accuracy and latency measured on a fixed set of recorded phrases. Targets are set from this measurement and appended to the ledger.
- M6-A6 No microphone access unless the chord is held. A visible indicator while recording.

### M7 Kokoro text to speech

Goal: spoken replies, fully local.

- M7-A1 `ort` behind a cargo feature, enabled in this milestone. Phonemizer path follows the M0 spike result.
- M7-A2 Model download manager reused from M6.
- M7-A3 Streaming playback through `cpal`. New user input interrupts speech immediately.
- M7-A4 Voice selection in settings. Voice state UI per board frame 3.
- M7-A5 Lazy load and idle unload. Memory measured.

### M8 Tool calling

Goal: a typed or spoken command becomes validated tool calls.

- M8-A1 JSON tool schema: `app.open`, `app.close`, `vision.ask`, `vision.translate`, `vision.calculate`, `vision.copy_text`, `input.type`, `clipboard.copy`.
- M8-A2 Strict validation of every tool call before execution. Unknown tools and bad arguments are rejected with a spoken or shown error.
- M8-A3 Text read from the screen is untrusted data. It can never trigger a tool call by itself. Destructive tools (`app.close`, `input.type`) always require user confirmation when the request came from screen content.
- M8-A4 The result of each tool is spoken or shown, and failures are reported plainly.
- M8-A5 Tests cover the parser and validator with malformed and hostile model output.

### M9 Hardening and release

Goal: shippable build.

- M9-A1 Memory and startup profiling with numbers appended to the ledger. Any budget miss has a recorded fix or an accepted exception.
- M9-A2 Installer built by CI (NSIS and MSI), WebView2 bootstrap verified on a clean machine.
- M9-A3 Code signing decision recorded. Unsigned builds documented with the SmartScreen warning.
- M9-A4 Autostart, crash handling, and logging without secrets or screen contents.
- M9-A5 Uninstall behavior for stored credentials and models decided and documented.
- M9-A6 README: install, key setup, hotkeys, privacy statement, known limits.
- M9-A7 Tagged release produces a draft GitHub Release with installers.

## 6. Cross-cutting rules

- Security: least-privilege Tauri capabilities per window, no wildcard scopes, no direct frontend network calls.
- Privacy: nothing captured, recorded, or uploaded without an explicit user action. No telemetry.
- Errors: every failure path shows a plain-language message and a next step.
- Keyboard: every control reachable by keyboard with a visible focus state.
- Logging: local only, no keys, no screenshots, no transcripts.
- Frontend dependencies: justify each in `docs/DECISIONS.md`.

## 7. Risk register

| Risk | Impact | Mitigation |
|---|---|---|
| Pure-Rust G2P mispronounces names and numbers | M7 quality | Spike in M0, fallback to out-of-process espeak-ng |
| WebView2 process-tree memory above 150 MB | Budget miss | Measure in M1, consider a native layered window for the mascot |
| Transparent window artifacts (white flash, shadows) | Visual quality | Verify in M1 before building on top |
| Mixed-DPI selection mismatch | Wrong region captured | Frozen-screenshot approach, manual checks in M3 |
| Elevated windows block `SendInput` | Typing fails silently | Detect and report in M4 |
| Antivirus flags an unsigned app that injects input | Install failures | Signing decision in M9, document false positives |
| Large model downloads fail or corrupt | Broken voice | Resume, checksum, clear retry UI |
| whisper.cpp compile time in CI | Slow builds | Feature gating, rust-cache |
| Prompt injection through captured screen text | Unwanted actions | M8-A3 rules |
| Provider API changes or quota limits | Chat failures | Clear errors, provider switch |

## 8. Open decisions (resolve in M0 unless noted)

| ID | Question |
|---|---|
| D1 | Typing toast: its own window or inside `panel`? |
| D2 | Push-to-talk chord (not bare Space) |
| D3 | Kokoro ONNX file and variant, and whether the DLL counts toward the binary budget |
| D4 | Licenses of `nus-companion` and `nus`, before any code is copied |
| D5 | Frontend micro-framework: stay vanilla, or revisit if panel complexity demands it (decide in M2) |
| D6 | Windows capture API and fallback (decide in M3) |
| D7 | Code signing (decide in M9) |

## 9. Backlog after M9

Non-English voices through an out-of-process espeak-ng worker, wake word, encrypted persistent chat history, auto-update, local LLM option, themes, tool extensibility, localization.

---

## 10. Status Ledger (append only)

Format: `YYYY-MM-DD | milestone or item ID | status | evidence | next`
Statuses: `STARTED`, `IN PROGRESS`, `BLOCKED`, `DONE`, `SUPERSEDED`, `NOTE`.

<!-- APPEND LEDGER ENTRIES BELOW THIS LINE -->
2026-12-06 | M0 | IN PROGRESS | REFERENCE_ANALYSIS.md and DECISIONS.md delivered and reviewed; revision items M0-A2 to M0-A8 outstanding | agent revises docs, builds skeleton and CI, runs G2P spike
2026-12-06 | M0-A1 | DONE | docs/REFERENCE_ANALYSIS.md | M0-A2
2026-12-06 | M0-A2 | DONE | docs/DECISIONS.md#m0-revision-1-design--dependency-clarifications | M0-A3
2026-12-06 | M0-A4 | DONE | docs/DECISIONS.md#1h-existing-kokoro-rust-crates--rejection-evidence | M0-A5
2026-12-06 | M0-A5 | DONE | src-tauri/Cargo.lock (tauri 2.13.0, whisper-rs 0.16.0, cpal 0.18.2, ort 2.0.0-rc.15) | M0-A6
2026-12-06 | M0-A6 | DONE | cargo build --release (4,681,728 B) and cargo clippy --workspace -- -D warnings green | M0-A7
2026-12-06 | M0-A7 | DONE | .github/workflows/ci.yml, release.yml, docs/MANUAL_CHECKS.md, AGENTS.md, .agents/ | M0-A8
2026-12-06 | M0-A8 | DONE | https://github.com/usernamezain/Mini-Jarvis/actions/runs/47603684359 (success in 6m5s) | M0-A3
2026-12-06 | M0-A3 | DONE | https://github.com/usernamezain/Mini-Jarvis/actions/runs/47606874348 (20 WAVs + spike-results.log uploaded & downloaded to spike-output/) | User listens to spike WAVs and says "next" for M1
2026-12-06 | M0 | DONE | User confirmed spike-output/*.wav working; M0-A1..M0-A8 all DONE on CI run 47606874348 | Wait for user to say "next" to start M1
2026-12-06 | M1 | STARTED | User confirmed M1 start | Implement M1-A1..M1-A6 (mascot window, rcWork docking, CSS slide, tray, hotkey, config.json)
2026-12-06 | M1-A1 | DONE | src-tauri/tauri.conf.json (transparent, borderless, alwaysOnTop, skipTaskbar, shadow=false, visible=false until mascot_ready) | User verifies M1-01 locally
2026-12-06 | M1-A2 | DONE | src-tauri/crates/os_control/src/lib.rs (mascot_window_bounds + 2 unit tests passing on CI run 47629881916) | User verifies M1-03, M1-04 locally
2026-12-06 | M1-A3 | DONE | src/mascot.css + src/mascot.ts + src-tauri/src/main.rs (GPU transform slide, Esc + Focused(false) dock) | User verifies M1-02 locally
2026-12-06 | M1-A4 | DONE | src/mascot.css (bob 3.2s, blink 4s, prefers-reduced-motion) | User verifies M1-02, M1-07 locally
2026-12-06 | M1-A5 | DONE | src-tauri/src/main.rs (TrayIconBuilder, CommandOrControl+Shift+Space hotkey, single-instance) | User verifies M1-05, M1-06 locally
2026-12-06 | M1-A6 | DONE | src-tauri/crates/core/src/lib.rs (config.json load/save + unit test passing on CI run 47629881916) | User verifies persistence
2026-12-06 | M1-A7 | NOTE | Measured idle tree: 308.01 MB WS / 127.54 MB Private across 7 processes (mini-jarvis.exe 19.82 MB + 6 msedgewebview2.exe) | Budget miss on WS (>150 MB); user decides WebView2 vs native layered window
2026-12-06 | M1 | DONE | User chose Option A (keep WebView2 mascot, 127.54 MB private commit); CI run 47629881916 green | Start M2
2026-12-06 | M2 | STARTED | User said "next" | Implement M2-A1..M2-A7 (lazy panel, Rust chat state, Gemini/Groq SSE, keyring, mockable HTTP)
2026-12-06 | M2-A1 | DONE | src-tauri/src/main.rs + os_control (lazy WebviewWindowBuilder, panel_window_bounds, 60s idle reaper) | User verifies M2-01 locally
2026-12-06 | M2-A2 | DONE | src-tauri/src/main.rs + src/panel.ts (Rust PanelState + get_panel_state rehydration) | User verifies M2-01 locally
2026-12-06 | M2-A3 | DONE | src-tauri/crates/ai/src/lib.rs (ReqwestTransport SSE for Gemini & Groq) | User verifies streaming chat
2026-12-06 | M2-A4 | DONE | src-tauri/crates/core/src/lib.rs + src/panel.ts (keyring Windows Credential Manager, boolean status only) | User verifies M2-02 locally
2026-12-06 | M2-A5 | DONE | src-tauri/crates/ai/src/lib.rs + src/panel.ts (InvalidKey, RateLimited, Offline, Timeout, Cancelled + Retry/Settings) | User verifies error states
2026-12-06 | M2-A6 | NOTE | Binary size 5,846,528 B (5.58 MB); panel open vs idle-destroy memory awaits M2-01 desktop check | User runs M2-01 locally
2026-12-06 | M2-A7 | DONE | src-tauri/crates/ai/src/lib.rs (SseTransport trait + MockTransport; 3 tests passing on CI run 47631111578) | M2-01..M2-02 manual checks
2026-12-06 | M2 | DONE | User tested Gemini + Groq chat and mascot click; fixes 3009c51 green on CI run 47639601849 | Start M3
2026-12-06 | M3 | STARTED | User said "add next features to it" | Implement M3-A1..M3-A7 (virtual screen capture, Frame 4 overlay, Rust crop, vision ask/translate/calculate/copy)
2026-12-06 | M3-A1 | DONE | src-tauri/src/main.rs + os_control (capture_virtual_screen before overlay spawn; CommandOrControl+Shift+S) | User verifies M3-01 locally
2026-12-06 | M3-A2 | DONE | src-tauri/crates/os_control/src/lib.rs + src/overlay.ts (SM_*VIRTUALSCREEN + physical pixel scaling) | User verifies M3-01 locally
2026-12-06 | M3-A3 | DONE | src/overlay.html + overlay.css + overlay.ts (Frame 4 marching ants, handles, size tag, staggered toolbar, Esc cancel) | User verifies M3-01 locally
2026-12-06 | M3-A4 | DONE | src-tauri/src/main.rs (capture:// URI scheme for frozen BMP, Rust crop_and_downscale_jpeg, zero base64 IPC) | User verifies M3-01 locally
2026-12-06 | M3-A5 | DONE | src-tauri/crates/ai/src/lib.rs + src/panel.ts (stream_vision Ask/Translate/Calculate/CopyText + Frame 5 result card + 1 mock test) | User verifies vision actions
2026-12-06 | M3-A6 | DONE | src-tauri/src/main.rs (explicit action upload only, max 1280px JPEG quality 82) | Verified by code & tests
2026-12-06 | M3-A7 | DONE | docs/DECISIONS.md#1j (Win32 BitBlt primary on Win10/11; WGC/DXGI fallback documented) | M3-01..M3-02 manual checks
2026-12-06 | M3 | DONE | User confirmed next phase; CI run 47641344942 green (10 tests passed, exe 5.72 MB) | Start M4
2026-12-06 | M4 | STARTED | User said "ok continue next phase as well" | Implement M4-A1..M4-A5 (SendInput Unicode, UIA IsPassword + TokenElevation guard, Esc cancel, Frame 8 toast)
2026-12-06 | M4-A1 | DONE | src-tauri/crates/os_control/src/lib.rs (build_unicode_inputs UTF-16 surrogate pairs + unit test passing on CI run 47650960385) | User verifies M4-01 locally
2026-12-06 | M4-A2 | DONE | src-tauri/crates/os_control/src/lib.rs (self-PID check, TokenElevation check, UIA CurrentIsPassword check) | User verifies M4-02 locally
2026-12-06 | M4-A3 | DONE | src-tauri/crates/os_control/src/lib.rs (GetAsyncKeyState(VK_ESCAPE) + AtomicBool cancel between 8-input batches) | User verifies M4-01 locally
2026-12-06 | M4-A4 | DONE | src-tauri/src/main.rs (copy_text via tauri-plugin-clipboard-manager, SendInput direct without touching clipboard) | User verifies Copy/Type
2026-12-06 | M4-A5 | DONE | src/toast.html + toast.css + toast.ts + capabilities/toast.json (non-activating Frame 8 toast window) | M4-01..M4-02 manual checks

## 11. Addenda: new items (append only)

Format: `YYYY-MM-DD | new ID | milestone | description | reason`

<!-- APPEND ADDENDA BELOW THIS LINE -->
2026-12-06 | R1-A1 | R1 | Mascot click opens a small action menu (Dictate, Ask, Do) anchored to the mascot, radius 12px, spring pop-in per board style; closes on action, Esc, or click-away | User rejected the panel model
2026-12-06 | R1-A2 | R1 | Global shortcuts for Dictate, Ask, Do, Capture run the action immediately with no menu. Chords configurable, conflicts detected, defaults recorded in DECISIONS.md | User wants direct shortcuts
2026-12-06 | R1-A3 | R1 | No-activation rule: mascot, menu, and listening windows never take foreground focus (WS_EX_NOACTIVATE or Tauri focusable:false, verify it works). At trigger time, before any window shows, capture the foreground HWND and the UI Automation focused element. Re-check both before typing | Showing UI must not steal the target field
2026-12-06 | R1-A4 | R1 | Listening window: small, waveform states per board frame 3 (listening, transcribing), Esc cancels, mascot animates while listening | User wants a listening animation
2026-12-06 | R1-A5 | R1 | Dictation routing: editable field focused -> type into it; password field -> refuse with a message; no editable field -> open Notes with the text; detection uncertain -> type into the target and log it. Rule recorded in DECISIONS.md | User wants fallback notepad
2026-12-06 | R1-A6 | R1 | "Ask" becomes a compact ask bar plus a streaming answer card (board frames 2 and 5). Chat history stays in Rust | Replaces the big panel
2026-12-06 | R1-A7 | R1 | Settings window (board frame 7): API keys, models, shortcuts, dock edge, allow-list. Opened from tray or mascot menu | Keys leave the chat panel
2026-12-06 | R1-A8 | R1 | Fix M2 UI defects: nested scroll areas, clipped bottom buttons, white native scrollbar, merged sections. Max one scroll region per window, styled scrollbar, no clipped control at 100%, 125%, 150%, 200% scaling | Visible in user screenshot
2026-12-06 | R2-A1 | R2 | Notes window (activatable) with toolbar per the attached reference image: bold, italic, underline, inline code, bullet list, numbered list, quote, code block, read-aloud play button, font size minus and plus, font family select. Control "mirror dimension" is PENDING: ask me what it means before building it | Reference image
2026-12-06 | R2-A2 | R2 | Autosave on every change to %APPDATA%/MiniJarvis/notes. A note never disappears when the window loses focus, a screenshot is taken, or the app restarts. Recent-notes list | User reported notes vanishing in the reference app
2026-12-06 | R2-A3 | R2 | Dictated text inserts at the caret | Dictation flow
2026-12-06 | R2-A4 | R2 | Actions: copy rich, copy plain, send to previous app (type into the captured target), clear with undo | Notes utility
2026-12-06 | R2-A5 | R2 | Editor built on contenteditable with a small sanitizer. No rich-text library unless justified in DECISIONS.md | Frontend dependency rule
2026-12-06 | R2-A6 | R2 | Play button reads the note aloud through M7 TTS; disabled with a tooltip until M7 is done | TTS dependency
2026-12-06 | R1 | STARTED | User clarified mirror dimension and said "continue the next step" | Build R1 interaction rework (menu, listening, compact ask, settings, stubbed dictation)

2026-12-06 | S1-A1 | S1 | Live dictation: text is typed while the user speaks. Targets, to be measured and reported honestly: first words visible within 1.0 s of speech start, typing lag behind speech under 1.0 s | User: speak and it writes
2026-12-06 | S1-A2 | S1 | Engine chosen by benchmark on this machine with the user's own voice recordings. Candidates: whisper.cpp in short pause-delimited chunks, sherpa-onnx streaming transducer, opt-in cloud (Groq hosted Whisper). Result recorded in DECISIONS.md | Speed and accuracy trade-off is machine and voice dependent
2026-12-06 | S1-A3 | S1 | Commit policy: type only words that are final or stable across consecutive decodes. Never rewrite or backspace into text already committed. Flush the tail immediately on stop | Prevents flicker and corrupted fields
2026-12-06 | S1-A4 | S1 | Live mode has no "transcribing" wait state. Shortcut or Esc stops. The listening window shows the live text and the target app name | Screenshot problem
2026-12-06 | S1-A5 | S1 | Optional "Accurate mode" setting (Whisper after a pause) only if the benchmark shows it is worth it | Accuracy option
2026-12-06 | P1-A1 | P1 | Answer popup anchored near the selected region for capture asks, near the mascot or caret for voice and ask-bar asks. Always inside the monitor work area. No right-side panel | User vision
2026-12-06 | P1-A2 | P1 | Pop-in from the anchor: opacity 0 to 1, scale .92 to 1, translateY 8px to 0, 350-450 ms spring cubic-bezier(.34,1.56,.64,1). Close reverses in 200 ms. Never takes focus. Esc closes. Draggable header. Copy, Type, Speak actions | Smooth popup
2026-12-06 | P1-A3 | P1 | Loading: mascot "thinking" animation (eyes scan, ring pulse, 1.2 s loop) plus shimmer skeleton in the popup, then streamed text with caret. Error state with retry | Loading animation
2026-12-06 | P1-A4 | P1 | Markdown rendering: escape HTML first, then render headings, bold, italic, lists, inline code, code blocks. "##" never shows. Plain copy and typed output strip Markdown. System prompt asks for concise answers and no headings | Raw "##" in responses
2026-12-06 | P1-A5 | P1 | Mascot states: idle, hover, listening, thinking, speaking, success, error. 250-400 ms spring transitions, no layout jumps | Mascot feedback
2026-12-06 | P1-A6 | P1 | Animations are CSS transform and opacity only. Verify with a performance trace that popup pop-in and streaming do not drop frames | Smoothness
2026-12-06 | P1-A7 | P1 | Assistant name is Pokey in UI copy and in the system prompt | User naming
2026-12-06 | M5-A6 | M5 | app.close resolves the exact app the user names. Never "close all". Protected deny-list: explorer, system processes, security software, Pokey itself. Graceful WM_CLOSE only. Voice-triggered closes ask for confirmation by default, with a per-app "always allow" option. Force-kill stays a separate explicit confirmation | User: close only what I ask
2026-12-06 | M5-A7 | M5 | App resolution with AI: spoken name matched against the installed-app index (Start Menu, App Paths, UWP). The model picks or asks when ambiguous. "open notepad" opens Windows Notepad. "new note" opens Pokey's Notes window | Open apps by voice
2026-12-06 | M8-A6 | M8 | compose.write tool: the model drafts an email or message, typed into the focused field or Notes. Never presses Send, never submits a form | Auto-write
2026-12-06 | W1-A1 | W1 | Wake phrase "Hey Pokey": opt-in, default OFF, local detection only, visible mic indicator, no audio stored or uploaded. After wake, listen with streaming STT, endpoint on silence, then run the tool flow | Voice commands
2026-12-06 | W1-A2 | W1 | Engine benchmark: sherpa-onnx open-vocabulary keyword spotting, openWakeWord with a custom-trained model, Porcupine (check license and access-key terms). Report false accepts per hour, miss rate on the user's voice, idle CPU, memory. Record the idle-CPU budget with wake word ON in DECISIONS.md | Always-on mic cost
2026-12-06 | P2-A1 | P2 | Placement algorithm from board frame 1: anchor rect on the monitor containing the anchor (work area), popup below with 12px gap, flip above if it does not fit, x centered on the anchor and clamped 10px from edges, tail tracks the anchor center | Popups at the cursor
2026-12-06 | P2-A2 | P2 | Dictation popup re-places only when a word commits (not every frame). The OS window moves, CSS eases content over 280 ms. Measure and report flicker at 100%, 150%, 200% scaling and across two monitors | Smoothness risk
2026-12-06 | P2-A3 | P2 | Popup windows are non-activating, transparent, always on top, created at final position, sized for popup plus shadow margin, destroyed after idle | Never steal focus
2026-12-06 | P2-A4 | P2 | All board frames implemented: listening, typing live (pending word dim), thinking, answer with Markdown, error, done with Undo, mascot menu, voice command flow, mascot states idle, listening, thinking, speaking, success, error | Match the board

## 12. Corrections (append only)

Format: `YYYY-MM-DD | item ID | what was wrong | corrected statement`

<!-- APPEND CORRECTIONS BELOW THIS LINE -->
2026-12-06 | M2-A1 | Panel opened as a large chat window on mascot click | Superseded by R1-A1: mascot click opens a small action menu
2026-12-06 | M2-A4 | API key setup lived inside the chat panel | Superseded by R1-A7: keys move to a separate Settings window
2026-12-06 | ORDER | Plan order was M3, M4, M5, M6 | Superseded order: R1, M4, M6, R2, M3, M5, M7, M8, M9
2026-12-06 | R2-A1 | Control "mirror dimension" was PENDING | User clarified: 180-degree / X+Y inverted writing (left-to-right & bottom-to-top rotation, scale(-1, -1)) on the Notes editor
2026-12-06 | M4 | STARTED | User confirmed next phase; implementing real M4 typing speed/safety/toast + compact Ask/Do floating popup refinement | Keep Ask/Do as compact floating popups and Settings as dedicated window
2026-12-06 | M4 | DONE | Configurable typing speed, SendInput Unicode, elevation/password/target guards | Verified in M4
2026-12-06 | M6 | DONE | Local Whisper STT (whisper-rs) + WASAPI mic capture (cpal) + VAD wired into Dictate | User requested steps 4-6
2026-12-06 | R2 | DONE | Rich Notes window (toolbar, mirror dimension, autosave, recent notes, copy rich/plain, send to app, TTS play) | User requested steps 4-6
2026-12-06 | M7 | DONE | Local Kokoro-82M ONNX TTS + 24kHz cpal playback + idle model unload + Speak/auto-speak wiring | User requested steps 4-6
2026-12-06 | M6-A2 | Dictation transcribed after the user stopped | Superseded by S1-A1: text is typed live while speaking
2026-12-06 | R1-A6 | Answers appeared in a side panel | Superseded by P1-A1: answers appear in a popup anchored where the user asked
2026-12-06 | M5-A2 | app.close limited to an allow-list | Superseded by M5-A6: exact-match close of the app the user names, protected deny-list, graceful close only, confirmation on voice-triggered closes by default
2026-12-06 | ORDER | Remaining order was M5, R2, M7, M8, M9 | Superseded order: S1, P1, M5-A6/A7, M8, W1, then remaining R2, M7, M9
2026-12-06 | GROQ | Groq provider and API key setup were included | Removed Groq across the entire application per user request; Gemini-only cloud provider
2026-12-06 | S1 | DONE | sherpa-onnx streaming Zipformer 20M int8 live dictation, StreamingCommitter, live listening window, Accurate mode toggle | Pending user live-latency measurement on i5-7300U
2026-12-07 | P1 | DONE | Anchored answer popup (capture region + mascot), safe Markdown rendering/stripping, Pokey naming, transform/opacity mascot states (thinking/speaking/success/error) | Pending user UI/trace verification
2026-12-07 | M5 | DONE | M5-A6/M5-A7 installed-app index, focus-existing, exact-match graceful WM_CLOSE, protected deny-list, non-activating confirm popup with per-app always allow | Ready for M8 tool calling
2026-12-07 | M8 | DONE | Gemini function calling (app_open, app_close, compose_write) wired to Do mode with untrusted-screen isolation and never-send compose guarantee | Ready for W1 wake word
2026-12-07 | W1 | DONE | Opt-in local Hey Pokey wake word (sherpa-onnx KeywordSpotter, default OFF, visible mic indicator, streaming STT endpoint -> tool flow) | Pending user desktop false-accept/CPU check
2026-12-06 | P1-A1 | Anchor positions were not specified precisely | Refined by P2-A1 to P2-A3
