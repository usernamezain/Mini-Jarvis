//! Audio capture, voice activity detection, and TTS playback pipelines.

use thiserror::Error;

/// Errors produced by audio capture or playback.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("audio pipeline not yet initialized: {0}")]
    Uninitialized(String),
}

/// Placeholder status for M0 workspace verification.
pub fn pipeline_ready() -> bool {
    #[cfg(feature = "audio-io")]
    {
        let _ = cpal::available_hosts();
    }
    true
}
