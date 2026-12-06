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

## M6 — Whisper STT
- **M6-01 Push-to-talk & WASAPI capture**: Hold `Ctrl+Alt`, speak a command, release. Expected: live equalizer reacts, Whisper transcribes accurately, and model unloads after idle timeout.

## M7 — Kokoro TTS
- **M7-01 Streaming playback & interrupt**: Speak a response with Kokoro-82M, then trigger new input mid-sentence. Expected: clear 24 kHz audio playback and immediate interruption on new input.
