# Decisions Index (append-only)

- `D-01` Vanilla TypeScript + Vite frontend (zero framework runtime) -> `docs/DECISIONS.md#1-frontend-framework--dependencies`
- `D-02` Three lazy windows (`mascot`, `panel`, `overlay`) + CSS `transform` slide animation -> `docs/DECISIONS.md#2-window-strategy--slide-animation`
- `D-03` `whisper-rs` (`0.16`) + `cpal` (`0.18`) for STT, lazy-loaded -> `docs/DECISIONS.md#3-speech-to-text-whisper`
- `D-04` `ort` (`2.0.0-rc.15`, `load-dynamic`) directly instead of existing Kokoro crates -> `docs/DECISIONS.md#4-text-to-speech-kokoro-82m--phonemizer` & `#1h-existing-kokoro-rust-crates--rejection-evidence`
- `D-05` Pure-Rust English G2P (`loqui-g2p`, GPL-free) + text pre-normalizer; optional out-of-process `espeak-ng` later -> `docs/DECISIONS.md#4-text-to-speech-kokoro-82m--phonemizer`
- `D-06` Mascot window fully inside `rcWork`, art CSS-clipped, sized for slide + bubble -> `docs/DECISIONS.md#1a-mascot-window-geometry--multi-monitor-behavior`
- `D-07` UI follows `mini-jarvis-ui-board.html` tokens; `knot3d.js` & glass CSS dropped; `nus` MIT / `nus-companion` Apache-2.0 -> `docs/DECISIONS.md#1b-ui-source-of-truth--reference-repo-licenses`
- `D-08` Typing toast uses own lazy non-activating `toast` window -> `docs/DECISIONS.md#1c-typing-toast-window-strategy`
- `D-09` Push-to-talk uses `Ctrl+Alt` modifier chord (not bare `Space`) -> `docs/DECISIONS.md#1d-push-to-talk-hotkey`
- `D-10` Panel chat state lives in Rust; panel rehydrates on create -> `docs/DECISIONS.md#1e-panel-state-ownership--rehydration`
- `D-11` `whisper-rs`, `ort`, `cpal` behind cargo features, off by default -> `docs/DECISIONS.md#1f-cargo-feature-gating-for-ml-crates`
- `D-12` Kokoro `kokoro-v1.0.int8.onnx` (~109-114 MB) + dynamic `onnxruntime.dll` (~11-14 MB) in `%APPDATA%/MiniJarvis/models/` -> `docs/DECISIONS.md#1g-kokoro-onnx-variant-sizes--binary-budget`
- `D-13` Option A: Keep WebView2 mascot (127.54 MB private commit, 308.01 MB shared WS) -> `docs/DECISIONS.md#1i-mascot-idle-memory-budget-m1-decision`
- `D-14` Win32 virtual-screen BitBlt capture + `capture://` URI scheme + Rust `image` crop (D6) -> `docs/DECISIONS.md#1j-windows-screen-capture-api--fallback-m3--d6`
- `D-15` Mascot click opens lazy action menu (`Dictate`, `Ask`, `Do`); separate compact `Ask` & `Settings` windows (`R1-A1..A8`) -> `docs/DECISIONS.md#1k-mascot-action-menu--compact-ask-model-r1-a1-r1-a6-r1-a7-r1-a8`
- `D-16` Direct global shortcuts for Dictate/Ask/Do/Capture -> `docs/DECISIONS.md#1l-global-shortcut-defaults--conflict-detection-r1-a2`
- `D-17` No-activation target capture + dictation routing (editable -> type, password -> refuse, none -> Notes) -> `docs/DECISIONS.md#1m-no-activation-target-capture--dictation-routing-r1-a3-r1-a5`
- `D-18` Notes window (`contenteditable` + sanitizer, autosave `%APPDATA%/MiniJarvis/notes/`, mirror dimension pending) -> `docs/DECISIONS.md#1n-notes-window-r2-a1a6`
