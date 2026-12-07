# Manual Verification Checklist (Desktop Session Required)

GitHub Actions (`windows-latest`) verifies compilation, lints, unit tests, and installer bundling, but cannot verify live desktop DWM composition, multi-monitor DPI, hardware audio, or interactive Win32 input. Verify the relevant items locally at the end of each milestone.

---

## M1 — Mascot Window, Tray, Hotkeys, Single-Instance
- **M1-01 Transparency & no WebView2 artifacts**: Launch `mini-jarvis.exe`. Inspect the `mascot` window against both light and dark wallpapers. Expected: crisp rounded mascot with no black/white rectangular halo, no shadow box, and clean alpha edges.
- **M1-02 Half-docked slide-out / slide-in**: Hover over the mascot, click it, then press `Esc` or click away. Expected: smooth spring slide-in/out with zero flicker, no `SetWindowPos` jitter, and half-clipped rest state inside the monitor work area.
- **M1-03 Multi-monitor & mixed-DPI boundary**: Dock mascot on the right edge of a primary monitor with a second monitor (at a different DPI scale, e.g. 100% vs 150%) to its right. Expected: mascot stays fully inside its own monitor's work area with no sliver bleeding onto the neighbor screen.
- **M1-04 Taskbar position & auto-hide**: Move the Windows taskbar or toggle taskbar auto-hide, or dock at the bottom edge. Expected: mascot stays clear of the taskbar (`rcWork`) and re-anchors cleanly.
- **M1-05 Tray icon & menu**: Click and right-click the system tray icon. Expected: toggle/dock/quit items work and quit cleanly exits all `msedgewebview2.exe` children.
- **M1-06 Global hotkey & single-instance**: Press the toggle hotkey while another app has focus, then launch a second `mini-jarvis.exe` instance. Expected: hotkey toggles the assistant; second launch exits immediately and focuses the existing instance.
- **M1-07 Idle memory & CPU**: Leave only `mascot` alive for 30s and measure `mini-jarvis.exe` + all `msedgewebview2.exe` children in Task Manager / Process Explorer. Expected: `< 150 MB` total working set and `~0%` CPU.

## M2 — Panel Window & AI Chat
- **M2-01 Lazy create & idle destroy**: Open `panel`, verify chat works, wait past idle timeout. Expected: `panel` WebView2 child process disappears from Task Manager on destroy and total memory drops back to mascot-only baseline; reopening rehydrates chat history from Rust.
- **M2-02 Keyring persistence**: Save Gemini/Groq API keys, restart the app. Expected: keys remain configured via Windows Credential Manager without plaintext files on disk.

## M3 — Screen Region Capture
- **M3-01 Mixed-DPI drag selection**: Trigger capture hotkey across monitors with different DPI scales, drag a rectangle, and release. Expected: dim overlay aligns pixel-for-pixel with the underlying desktop and cropped region matches the selection.
- **M3-02 Fullscreen app behavior**: Trigger capture or mascot hotkey over a borderless-fullscreen app. Expected: overlay appears above or recovers cleanly without crashing.

## M4 — Typing Injection & Clipboard
- **M4-01 SendInput Unicode injection**: Focus Notepad / browser input, trigger typing injection (`input.type`) with mixed ASCII, Unicode, and newlines. Expected: text types cleanly, `toast` window never steals focus, and `Esc` cancels mid-stream.
- **M4-02 Elevated (admin) window refusal**: Focus an elevated window (e.g. Admin PowerShell / Task Manager) and trigger typing injection. Expected: fails gracefully with a clear error message, no crash or hang.

## M5 — App Control
- **M5-01 Allow-listed open & graceful close**: Open an allow-listed app (`Spotify` / `Notepad`) and close it with confirmation. Expected: confirmation dialog appears, `WM_CLOSE` closes gracefully without force-killing.

## M6 — Whisper STT & Dictation Targets
- **M6-01 Push-to-talk & WASAPI capture**: Hold `Ctrl+Alt` (or press Dictate shortcut), speak a command, release/stop. Expected: live equalizer reacts, Whisper transcribes accurately, and model unloads after idle timeout.
- **M6-02 Chrome `<input>`**: Focus a single-line `<input>` in Chrome and dictate. Expected: text types into the input without stealing focus.
- **M6-03 Chrome `<textarea>`**: Focus a multi-line `<textarea>` in Chrome and dictate. Expected: text types into the textarea with newlines preserved.
- **M6-04 Edge**: Focus an input/textarea in Microsoft Edge and dictate. Expected: text types cleanly at caret.
- **M6-05 VS Code**: Focus an editor tab in VS Code and dictate. Expected: text inserts at cursor; no shortcut conflict.
- **M6-06 Notepad**: Focus Notepad and dictate. Expected: text types into document; `toast` shows target without stealing focus.
- **M6-07 WhatsApp Desktop**: Focus a chat composer in WhatsApp Desktop and dictate. Expected: text types into message box without sending prematurely.
- **M6-08 Microsoft Word**: Focus a Word document and dictate. Expected: text inserts at caret cleanly.
- **M6-09 Password field**: Focus a `<input type="password">` or Windows password box and dictate. Expected: refused with a clear message; zero characters typed.
- **M6-10 Game or app with global hotkeys**: Trigger Dictate while an app/game with its own hotkeys is focused. Expected: no crash, chord conflict reported if registration fails.
- **M6-11 Elevated (admin) window**: Focus Admin PowerShell / Task Manager and dictate. Expected: refused with a clear elevated-target message; no crash.
- **M6-12 No editable field (Notes fallback)**: Click desktop or non-editable area and dictate. Expected: `Notes` window opens with dictated text at the caret.

## M7 — Kokoro TTS
- **M7-01 Streaming playback & interrupt**: Speak a response with Kokoro-82M, then trigger new input mid-sentence. Expected: clear 24 kHz audio playback and immediate interruption on new input.
- **W1-01 Opt-in wake word & visible mic indicator**: Ensure Settings has `Wake word ("Hey Pokey", local)` unchecked by default (mic closed). Enable it (requires `kws-gigaspeech-3.3m` model files in `%APPDATA%/MiniJarvis/models/kws-gigaspeech-3.3m/`: `encoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx`, `decoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx`, `joiner-epoch-12-avg-2-chunk-16-left-64.int8.onnx`, `tokens.txt`). Expected: green `.mic-ind` indicator appears on the Pokey mascot while armed and disappears immediately when disabled.
- **W1-02 "Hey Pokey" voice command flow**: While armed, speak `"Hey Pokey, open Notepad"` (and `"Hey Pokey, write an email to..."` or `"Hey Pokey, close Notepad"`). Expected: Pokey wakes without stealing foreground focus, streams the spoken command until silence endpoint, runs `Do` tool calling, opens/closes/types without pressing Send, and returns to armed idle listening.
- **W1-03 Wake word false-accept & miss rate**: Leave `"Hey Pokey"` armed for 1 hour of normal speech/background audio, and test 10 deliberate `"Hey Pokey"` utterances. Expected: record false accepts/hr and miss rate on your voice; verify no audio files are written to `%APPDATA%/MiniJarvis/`.
- **P2-01 Caret-anchored dictation & edge flip**: Focus Notepad near the bottom of the screen and trigger Dictate (`Ctrl+Alt+D`). Expected: listening popup spawns below/above the caret with a `12px` gap and tail pointing at the caret; near the bottom it flips above with tail on the bottom edge; re-places only on word commits without stealing focus.
- **P2-02 Capture glow, toolbar & answer popup at right edge**: Capture a region near the right/bottom edge. Expected: selection pulses accent glow (`1.6s`), action toolbar pops with `55ms` stagger clamped `10px` from edges with tail pointing at selection, and Answer popup replaces it at the same anchor without jumping during streaming.
- **P2-03 Multi-monitor & DPI flicker check (100%, 150%, 200%)**: Test Dictate, Capture, and Mascot menu across 100%, 150%, and 200% DPI scaling and across two monitors. Expected: zero OS shadow/tail clipping, zero flicker during word commits, and popups stay inside the anchor's monitor work area.
- **P2-04 Mascot states & Done Undo**: Verify `idle`, `listen`, `think`, `speak`, `ok` (green squint + `Typed N words` + `Undo`), and `err` (coral tilt + `Open settings` / `Retry`).
