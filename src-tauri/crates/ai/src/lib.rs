//! Local ML inference (Whisper STT, Kokoro TTS) and cloud LLM providers (Gemini, Groq).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported cloud LLM providers (BYOK).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LlmProvider {
    #[default]
    Gemini,
    Groq,
}

/// Errors produced by AI inference or provider calls.
#[derive(Debug, Error)]
pub enum AiError {
    #[error("provider not configured: {0}")]
    NotConfigured(String),
}

#[cfg(feature = "stt")]
pub fn whisper_feature_enabled() -> bool {
    let _ = core::mem::size_of::<whisper_rs::WhisperContextParameters>();
    true
}

#[cfg(feature = "tts")]
pub fn tts_feature_enabled() -> bool {
    let _ = core::mem::size_of::<ort::session::Session>();
    let _ = core::any::type_name::<loqui_g2p::G2p>();
    true
}
