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
