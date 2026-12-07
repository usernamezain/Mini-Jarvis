Milestone: W1 (STEP 6: Opt-in local "Hey Pokey" wake word) | Status: GATE — WAITING FOR USER "next"
Last action: Implemented W1-A1/W1-A2 opt-in local "Hey Pokey" wake word (`WakeWordEngine` via `sherpa-onnx::KeywordSpotter`, visible `.mic-ind` mascot indicator, Settings toggle default OFF, `spawn_wake_word_loop` -> streaming STT silence-endpoint -> `execute_do_command_internal`). CI run 47796614638 green (22 tests passed), `dev-latest` updated.
Next action: Wait for user testing feedback and "next" (remaining milestones R2/M7/M9 or UI polish as requested).
Blockers: Live `"Hey Pokey"` E2E requires `kws-gigaspeech-3.3m` model files in `%APPDATA%/MiniJarvis/models/kws-gigaspeech-3.3m/` and user's Gemini API key in Settings.
Waiting on user: "next"
