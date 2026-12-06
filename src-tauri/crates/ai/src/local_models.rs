//! Local Whisper STT and Kokoro-82M ONNX TTS engines plus model-download helpers.

use crate::AiError;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const WHISPER_MODEL_FILE: &str = "ggml-base.en.bin";
pub const KOKORO_MODEL_FILE: &str = "kokoro-v1.0.int8.onnx";
pub const ONNXRUNTIME_DLL_FILE: &str = "onnxruntime.dll";

pub const WHISPER_BASE_EN_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";
pub const KOKORO_MODEL_URL: &str =
    "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/onnx/model_quantized.onnx";
pub const KOKORO_VOICE_BASE_URL: &str =
    "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/voices";

#[derive(Debug, Clone, Serialize)]
pub struct LocalModelsStatus {
    pub whisper_ready: bool,
    pub kokoro_ready: bool,
    pub whisper_path: String,
    pub kokoro_path: String,
}

pub fn whisper_model_path(models_dir: &Path) -> PathBuf {
    models_dir.join(WHISPER_MODEL_FILE)
}

pub fn kokoro_model_path(models_dir: &Path) -> PathBuf {
    models_dir.join(KOKORO_MODEL_FILE)
}

pub fn kokoro_voice_path(models_dir: &Path, voice: &str) -> PathBuf {
    let clean = voice
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect::<String>();
    let name = if clean.is_empty() {
        "af_heart".to_string()
    } else {
        clean
    };
    models_dir.join(format!("{name}.bin"))
}

pub fn check_local_models(models_dir: &Path, voice: &str) -> LocalModelsStatus {
    let wp = whisper_model_path(models_dir);
    let kp = kokoro_model_path(models_dir);
    let vp = kokoro_voice_path(models_dir, voice);
    LocalModelsStatus {
        whisper_ready: wp.is_file(),
        kokoro_ready: kp.is_file() && vp.is_file(),
        whisper_path: wp.display().to_string(),
        kokoro_path: kp.display().to_string(),
    }
}

/// Downloads `url` to `dest` atomically via a `.part` file if `dest` does not exist.
pub async fn download_file_if_missing(url: &str, dest: &Path) -> Result<(), AiError> {
    if dest.is_file() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AiError::Provider(e.to_string()))?;
    }
    let part = dest.with_extension("part");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| AiError::Provider(e.to_string()))?;
    let resp = client.get(url).send().await.map_err(|e| {
        if e.is_connect() {
            AiError::Offline
        } else if e.is_timeout() {
            AiError::Timeout
        } else {
            AiError::Provider(e.to_string())
        }
    })?;
    if !resp.status().is_success() {
        return Err(AiError::Provider(format!(
            "model download HTTP {}",
            resp.status().as_u16()
        )));
    }
    use futures_util::StreamExt;
    use std::io::Write;
    let mut file = std::fs::File::create(&part).map_err(|e| AiError::Provider(e.to_string()))?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| AiError::Provider(e.to_string()))?;
        file.write_all(&bytes)
            .map_err(|e| AiError::Provider(e.to_string()))?;
    }
    file.flush()
        .map_err(|e| AiError::Provider(e.to_string()))?;
    drop(file);
    std::fs::rename(&part, dest).map_err(|e| AiError::Provider(e.to_string()))?;
    Ok(())
}

/// Splits long text into natural sentence chunks for low-latency Kokoro synthesis.
pub fn split_sentences_for_tts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(ch);
        if matches!(ch, '.' | '!' | '?' | '\n') && cur.trim().len() >= 8 {
            let s = cur.trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            cur.clear();
        }
    }
    let rem = cur.trim().to_string();
    if !rem.is_empty() {
        out.push(rem);
    }
    out
}

/// Lightweight text pre-normalizer for abbreviations, units, shortcuts, and URLs.
pub fn normalize_for_tts(input: &str) -> String {
    input
        .replace("Ctrl+", "Control ")
        .replace("Alt+", "Alt ")
        .replace("Shift+", "Shift ")
        .replace("°F", " degrees Fahrenheit")
        .replace("°C", " degrees Celsius")
        .replace("kHz", " kilohertz")
        .replace("MHz", " megahertz")
        .replace("ms", " milliseconds")
        .replace("https://", "H T T P S ")
        .replace("http://", "H T T P ")
        .replace(['\\', '/'], " ")
        .replace('@', " at ")
}

/// Local Whisper STT engine.
pub struct WhisperSttEngine {
    #[cfg(feature = "stt")]
    ctx: whisper_rs::WhisperContext,
}

impl WhisperSttEngine {
    pub fn load(model_path: &Path) -> Result<Self, AiError> {
        #[cfg(feature = "stt")]
        {
            if !model_path.is_file() {
                return Err(AiError::Provider(format!(
                    "Whisper model missing at {}",
                    model_path.display()
                )));
            }
            let path_str = model_path.to_string_lossy();
            let ctx = whisper_rs::WhisperContext::new_with_params(
                &path_str,
                whisper_rs::WhisperContextParameters::default(),
            )
            .map_err(|e| AiError::Provider(format!("whisper load failed: {e}")))?;
            Ok(Self { ctx })
        }
        #[cfg(not(feature = "stt"))]
        {
            let _ = model_path;
            Err(AiError::Provider("stt feature is not enabled".into()))
        }
    }

    pub fn transcribe_16k_mono(&self, audio_16k: &[f32]) -> Result<String, AiError> {
        if audio_16k.is_empty() {
            return Ok(String::new());
        }
        #[cfg(feature = "stt")]
        {
            let mut state = self
                .ctx
                .create_state()
                .map_err(|e| AiError::Provider(format!("whisper state failed: {e}")))?;
            let mut params = whisper_rs::FullParams::new(
                whisper_rs::SamplingStrategy::Greedy { best_of: 1 },
            );
            params.set_language(Some("en"));
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);

            state
                .full(params, audio_16k)
                .map_err(|e| AiError::Provider(format!("whisper inference failed: {e}")))?;

            let mut out = String::new();
            for segment in state.as_iter() {
                if let Ok(txt) = segment.to_str_lossy() {
                    out.push_str(&txt);
                }
            }
            Ok(out.trim().to_string())
        }
        #[cfg(not(feature = "stt"))]
        {
            let _ = audio_16k;
            Err(AiError::Provider("stt feature is not enabled".into()))
        }
    }
}

/// Local Kokoro-82M ONNX TTS engine.
pub struct KokoroTtsEngine {
    #[cfg(feature = "tts")]
    session: ort::session::Session,
    #[cfg(feature = "tts")]
    vocab: std::collections::HashMap<char, i64>,
    #[cfg(feature = "tts")]
    voice_pack: Vec<f32>,
    #[cfg(feature = "tts")]
    g2p: loqui_g2p::G2p,
}

impl KokoroTtsEngine {
    pub fn load(models_dir: &Path, voice: &str) -> Result<Self, AiError> {
        #[cfg(feature = "tts")]
        {
            use ort::session::builder::GraphOptimizationLevel;
            use ort::session::Session;
            use std::collections::HashMap;

            let model_path = kokoro_model_path(models_dir);
            let voice_path = kokoro_voice_path(models_dir, voice);
            let dll_path = models_dir.join(ONNXRUNTIME_DLL_FILE);

            if !model_path.is_file() || !voice_path.is_file() {
                return Err(AiError::Provider(
                    "Kokoro-82M model or voice file missing in %APPDATA%/MiniJarvis/models".into(),
                ));
            }

            let env = if dll_path.is_file() {
                ort::init_from(&dll_path)
                    .map_err(|e| AiError::Provider(e.to_string()))?
                    .build()
                    .map_err(|e| AiError::Provider(e.to_string()))?
            } else {
                ort::init()
                    .build()
                    .map_err(|e| AiError::Provider(e.to_string()))?
            };

            let vocab_raw: HashMap<String, i64> =
                serde_json::from_str(include_str!("../data/kokoro_vocab.json"))
                    .map_err(|e| AiError::Provider(e.to_string()))?;
            let vocab: HashMap<char, i64> = vocab_raw
                .into_iter()
                .filter_map(|(k, v)| Some((k.chars().next()?, v)))
                .collect();

            let voice_bytes =
                std::fs::read(&voice_path).map_err(|e| AiError::Provider(e.to_string()))?;
            let voice_pack: Vec<f32> = voice_bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect();

            let session = Session::builder(&env)
                .map_err(|e| AiError::Provider(e.to_string()))?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| AiError::Provider(e.to_string()))?
                .with_intra_threads(4)
                .map_err(|e| AiError::Provider(e.to_string()))?
                .commit_from_file(&model_path)
                .map_err(|e| AiError::Provider(e.to_string()))?;

            let g2p = loqui_g2p::G2p::new(loqui_g2p::Dialect::American, loqui_g2p::OovFallback::Neural)
                .map_err(|e| AiError::Provider(e.to_string()))?;

            Ok(Self {
                session,
                vocab,
                voice_pack,
                g2p,
            })
        }
        #[cfg(not(feature = "tts"))]
        {
            let _ = (models_dir, voice);
            Err(AiError::Provider("tts feature is not enabled".into()))
        }
    }

    pub fn synthesize_sentence(&mut self, raw: &str, speed_val: f32) -> Result<Vec<f32>, AiError> {
        #[cfg(feature = "tts")]
        {
            use ort::value::Tensor;
            const STYLE_DIM: usize = 256;
            const MAX_PHONEMES: usize = 510;

            let norm = normalize_for_tts(raw);
            let phonemes = self.g2p.phonemize(&norm);
            let clipped: String = phonemes.chars().take(MAX_PHONEMES).collect();
            let count = clipped.chars().count().clamp(1, MAX_PHONEMES);
            let ids: Vec<i64> = std::iter::once(0)
                .chain(clipped.chars().filter_map(|c| self.vocab.get(&c).copied()))
                .chain(std::iter::once(0))
                .collect();
            let row = (count - 1).min(self.voice_pack.len().saturating_div(STYLE_DIM).saturating_sub(1));
            let start = row * STYLE_DIM;
            let end = start + STYLE_DIM;
            if end > self.voice_pack.len() {
                return Err(AiError::Provider("voice pack too small".into()));
            }
            let style_slice = &self.voice_pack[start..end];

            let input_ids = Tensor::from_array(([1usize, ids.len()], ids))
                .map_err(|e| AiError::Provider(e.to_string()))?;
            let style = Tensor::from_array(([1usize, STYLE_DIM], style_slice.to_vec()))
                .map_err(|e| AiError::Provider(e.to_string()))?;
            let speed = Tensor::from_array(([1usize], vec![speed_val.clamp(0.5, 2.0)]))
                .map_err(|e| AiError::Provider(e.to_string()))?;

            let outputs = self
                .session
                .run(ort::inputs![
                    "input_ids" => input_ids,
                    "style" => style,
                    "speed" => speed
                ])
                .map_err(|e| AiError::Provider(e.to_string()))?;
            let (_, samples) = outputs["waveform"]
                .try_extract_tensor::<f32>()
                .map_err(|e| AiError::Provider(e.to_string()))?;
            Ok(samples.to_vec())
        }
        #[cfg(not(feature = "tts"))]
        {
            let _ = (raw, speed_val);
            Err(AiError::Provider("tts feature is not enabled".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_long_text_into_sentences() {
        let chunks = split_sentences_for_tts("Hello world. How are you today? Great!");
        assert_eq!(chunks.len(), 3);
    }

    #[test]
    fn normalizes_shortcuts_and_units() {
        let s = normalize_for_tts("Press Ctrl+Shift+A at 10ms");
        assert!(s.contains("Control Shift A"));
        assert!(s.contains("milliseconds"));
    }
}
