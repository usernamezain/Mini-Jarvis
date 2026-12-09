//! Local Whisper STT and Kokoro-82M ONNX TTS engines plus model-download helpers.

use crate::AiError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct ReleaseAssetInfo {
    pub size: u64,
    pub updated_at: String,
    pub download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhReleaseAssetRaw {
    name: String,
    size: u64,
    browser_download_url: String,
    updated_at: String,
}

#[derive(Debug, Deserialize)]
struct GhReleaseRaw {
    assets: Vec<GhReleaseAssetRaw>,
}

/// Fetches the download URL, size, and timestamp for `asset_name` from a GitHub release tag.
pub async fn fetch_github_release_asset(
    repo: &str,
    tag: &str,
    asset_name: &str,
) -> Result<ReleaseAssetInfo, AiError> {
    let url = format!("https://api.github.com/repos/{repo}/releases/tags/{tag}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| AiError::Provider(e.to_string()))?;
    let resp = client
        .get(&url)
        .header("User-Agent", "Mini-Jarvis-Updater")
        .send()
        .await
        .map_err(|e| AiError::Provider(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AiError::Provider(format!(
            "GitHub API HTTP {}",
            resp.status().as_u16()
        )));
    }
    let rel: GhReleaseRaw = resp
        .json()
        .await
        .map_err(|e| AiError::Provider(e.to_string()))?;
    let asset = rel
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(asset_name))
        .ok_or_else(|| AiError::Provider(format!("{asset_name} not found in {tag}")))?;
    Ok(ReleaseAssetInfo {
        size: asset.size,
        updated_at: asset.updated_at,
        download_url: asset.browser_download_url,
    })
}

pub const WHISPER_MODEL_FILE: &str = "ggml-base.en.bin";
pub const KOKORO_MODEL_FILE: &str = "kokoro-v1.0.int8.onnx";
pub const ONNXRUNTIME_DLL_FILE: &str = "onnxruntime.dll";
pub const ONNXRUNTIME_NUPKG_URL: &str =
    "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.32.0/microsoft.ml.onnxruntime.1.32.0.nupkg";
pub const PARAKEET_DIR_NAME: &str = "parakeet-tdt-0.6b-v3";
pub const PARAKEET_TAR_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2";

pub const WHISPER_BASE_EN_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";
pub const KOKORO_MODEL_URL: &str =
    "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/onnx/model_quantized.onnx";
pub const KOKORO_VOICE_BASE_URL: &str =
    "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/voices";
pub const STREAMING_STT_BASE_URL: &str =
    "https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17/resolve/main";
pub const STREAMING_ENCODER_FILE: &str = "encoder-epoch-99-avg-1.int8.onnx";
pub const STREAMING_DECODER_FILE: &str = "decoder-epoch-99-avg-1.onnx";
pub const STREAMING_JOINER_FILE: &str = "joiner-epoch-99-avg-1.int8.onnx";
pub const STREAMING_TOKENS_FILE: &str = "tokens.txt";
pub const KWS_DIR_NAME: &str = "kws-gigaspeech-3.3m";
pub const KWS_TAR_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2";

pub fn kws_model_dir(models_dir: &Path) -> PathBuf {
    models_dir.join(KWS_DIR_NAME)
}

pub fn parakeet_model_dir(models_dir: &Path) -> PathBuf {
    models_dir.join(PARAKEET_DIR_NAME)
}

/// Downloads and extracts `onnxruntime.dll` (Microsoft.ML.OnnxRuntime 1.32.0 win-x64) if missing, reporting progress.
pub async fn ensure_onnxruntime_dll_with_progress<F>(
    models_dir: &Path,
    on_progress: F,
) -> Result<PathBuf, AiError>
where
    F: FnMut(u64, Option<u64>),
{
    let dll = models_dir.join(ONNXRUNTIME_DLL_FILE);
    if dll.is_file() {
        let len = std::fs::metadata(&dll).map(|m| m.len()).unwrap_or(1);
        let mut cb = on_progress;
        cb(len, Some(len));
        return Ok(dll);
    }
    let tmp_zip = models_dir.join("ort.nupkg.zip");
    let tmp_dir = models_dir.join("_ort_extract");
    download_file_with_progress(ONNXRUNTIME_NUPKG_URL, &tmp_zip, on_progress).await?;
    let zip_clone = tmp_zip.clone();
    let dir_clone = tmp_dir.clone();
    let dll_clone = dll.clone();
    tokio::task::spawn_blocking(move || -> Result<(), AiError> {
        let _ = std::fs::remove_dir_all(&dir_clone);
        let mut cmd = std::process::Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-Command",
            &format!(
                "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                zip_clone.display().to_string().replace('\'', "''"),
                dir_clone.display().to_string().replace('\'', "''")
            ),
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let status = cmd
            .status()
            .map_err(|e| AiError::Provider(format!("extract onnxruntime.dll failed: {e}")))?;
        if !status.success() {
            return Err(AiError::Provider("Expand-Archive failed for onnxruntime.dll".into()));
        }
        let extracted = dir_clone.join("runtimes").join("win-x64").join("native").join("onnxruntime.dll");
        if !extracted.is_file() {
            return Err(AiError::Provider("onnxruntime.dll missing inside NuGet archive".into()));
        }
        std::fs::copy(&extracted, &dll_clone).map_err(|e| AiError::Provider(e.to_string()))?;
        let _ = std::fs::remove_dir_all(&dir_clone);
        let _ = std::fs::remove_file(&zip_clone);
        Ok(())
    })
    .await
    .map_err(|e| AiError::Provider(e.to_string()))??;
    Ok(dll)
}

/// Downloads and extracts `onnxruntime.dll` (Microsoft.ML.OnnxRuntime 1.32.0 win-x64) if missing.
pub async fn ensure_onnxruntime_dll(models_dir: &Path) -> Result<PathBuf, AiError> {
    ensure_onnxruntime_dll_with_progress(models_dir, |_, _| {}).await
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelPackStatus {
    pub id: String,
    pub name: String,
    pub description: String,
    pub installed: bool,
    pub size_mb: f64,
}

fn dir_or_files_size(paths: &[PathBuf]) -> (bool, f64) {
    let mut total: u64 = 0;
    let mut all_ok = true;
    for p in paths {
        if p.is_file() {
            total = total.saturating_add(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
        } else {
            all_ok = false;
        }
    }
    (all_ok, (total as f64) / (1024.0 * 1024.0))
}

pub fn list_model_packs(models_dir: &Path, voice: &str) -> Vec<ModelPackStatus> {
    let s_dir = streaming_stt_dir(models_dir);
    let (s_ok, s_mb) = dir_or_files_size(&[
        s_dir.join(STREAMING_ENCODER_FILE),
        s_dir.join(STREAMING_DECODER_FILE),
        s_dir.join(STREAMING_JOINER_FILE),
        s_dir.join(STREAMING_TOKENS_FILE),
    ]);
    let p_dir = parakeet_model_dir(models_dir);
    let (p_ok, p_mb) = dir_or_files_size(&[
        p_dir.join("encoder.int8.onnx"),
        p_dir.join("decoder.int8.onnx"),
        p_dir.join("joiner.int8.onnx"),
        p_dir.join("tokens.txt"),
    ]);
    let (k_ok, k_mb) = dir_or_files_size(&[
        kokoro_model_path(models_dir),
        kokoro_voice_path(models_dir, voice),
        models_dir.join(ONNXRUNTIME_DLL_FILE),
    ]);
    let w_dir = kws_model_dir(models_dir);
    let (w_ok, w_mb) = dir_or_files_size(&[
        w_dir.join("encoder.onnx"),
        w_dir.join("decoder.onnx"),
        w_dir.join("joiner.onnx"),
        w_dir.join("tokens.txt"),
    ]);
    vec![
        ModelPackStatus {
            id: "streaming".into(),
            name: "Live Dictation (Zipformer 20M)".into(),
            description: "Fast streaming English dictation (~45 MB)".into(),
            installed: s_ok,
            size_mb: s_mb,
        },
        ModelPackStatus {
            id: "parakeet".into(),
            name: "Accurate Offline (Parakeet TDT 0.6B v3)".into(),
            description: "High-accuracy offline English STT via sherpa-onnx (~465 MB)".into(),
            installed: p_ok,
            size_mb: p_mb,
        },
        ModelPackStatus {
            id: "kokoro".into(),
            name: "Voice Output (Kokoro-82M + ONNX)".into(),
            description: "Natural local TTS speech (~125 MB)".into(),
            installed: k_ok,
            size_mb: k_mb,
        },
        ModelPackStatus {
            id: "kws".into(),
            name: "Wake Word (Hey Pokey KWS 3.3M)".into(),
            description: "Local opt-in Hey Pokey detector (~5 MB)".into(),
            installed: w_ok,
            size_mb: w_mb,
        },
    ]
}

pub fn delete_model_pack(models_dir: &Path, id: &str, voice: &str) -> Result<(), AiError> {
    match id {
        "streaming" => {
            let d = streaming_stt_dir(models_dir);
            if d.exists() {
                std::fs::remove_dir_all(&d).map_err(|e| AiError::Provider(e.to_string()))?;
            }
        }
        "parakeet" => {
            let d = parakeet_model_dir(models_dir);
            if d.exists() {
                std::fs::remove_dir_all(&d).map_err(|e| AiError::Provider(e.to_string()))?;
            }
        }
        "kokoro" => {
            for p in [
                kokoro_model_path(models_dir),
                kokoro_voice_path(models_dir, voice),
                models_dir.join(ONNXRUNTIME_DLL_FILE),
            ] {
                if p.exists() {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        "kws" => {
            let d = kws_model_dir(models_dir);
            if d.exists() {
                std::fs::remove_dir_all(&d).map_err(|e| AiError::Provider(e.to_string()))?;
            }
        }
        other => return Err(AiError::Provider(format!("Unknown model pack: {other}"))),
    }
    Ok(())
}

/// Downloads and extracts a `.tar.bz2` model archive into `dest_dir`, mapping archive file names via `map_name`.
async fn download_and_extract_tar_bz2<F>(
    url: &str,
    dest_dir: &Path,
    map_name: fn(&str) -> Option<&'static str>,
    on_progress: F,
) -> Result<(), AiError>
where
    F: FnMut(u64, Option<u64>),
{
    std::fs::create_dir_all(dest_dir).map_err(|e| AiError::Provider(e.to_string()))?;
    let archive_path = dest_dir.join("archive.tar.bz2");
    let _ = std::fs::remove_file(&archive_path);
    download_file_with_progress(url, &archive_path, on_progress).await?;

    let arch_clone = archive_path.clone();
    let dir_clone = dest_dir.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<(), AiError> {
        let file = std::fs::File::open(&arch_clone).map_err(|e| AiError::Provider(e.to_string()))?;
        let bz = bzip2_rs::DecoderReader::new(std::io::BufReader::new(file));
        let mut archive = tar::Archive::new(bz);
        let entries = archive.entries().map_err(|e| AiError::Provider(e.to_string()))?;
        for entry_res in entries {
            let mut entry = entry_res.map_err(|e| AiError::Provider(e.to_string()))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry.path().map_err(|e| AiError::Provider(e.to_string()))?;
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some(target_name) = map_name(fname) {
                let out_path = dir_clone.join(target_name);
                let mut out_file =
                    std::fs::File::create(&out_path).map_err(|e| AiError::Provider(e.to_string()))?;
                std::io::copy(&mut entry, &mut out_file)
                    .map_err(|e| AiError::Provider(e.to_string()))?;
            }
        }
        let _ = std::fs::remove_file(&arch_clone);
        Ok(())
    })
    .await
    .map_err(|e| AiError::Provider(e.to_string()))?
}

fn map_kws_entry(fname: &str) -> Option<&'static str> {
    if fname == "tokens.txt" {
        Some("tokens.txt")
    } else if fname.starts_with("encoder") && fname.ends_with(".int8.onnx") {
        Some("encoder.onnx")
    } else if fname.starts_with("decoder") && fname.ends_with(".int8.onnx") {
        Some("decoder.onnx")
    } else if fname.starts_with("joiner") && fname.ends_with(".int8.onnx") {
        Some("joiner.onnx")
    } else {
        None
    }
}

fn map_parakeet_entry(fname: &str) -> Option<&'static str> {
    match fname {
        "encoder.int8.onnx" => Some("encoder.int8.onnx"),
        "decoder.int8.onnx" => Some("decoder.int8.onnx"),
        "joiner.int8.onnx" => Some("joiner.int8.onnx"),
        "tokens.txt" => Some("tokens.txt"),
        _ => None,
    }
}

pub fn parakeet_is_installed(models_dir: &Path) -> bool {
    let d = parakeet_model_dir(models_dir);
    ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"]
        .iter()
        .all(|f| d.join(f).is_file())
}

pub async fn ensure_parakeet_models_with_progress<F>(
    models_dir: &Path,
    on_progress: F,
) -> Result<PathBuf, AiError>
where
    F: FnMut(u64, Option<u64>),
{
    let dir = parakeet_model_dir(models_dir);
    if !parakeet_is_installed(models_dir) {
        download_and_extract_tar_bz2(PARAKEET_TAR_URL, &dir, map_parakeet_entry, on_progress).await?;
    }
    Ok(dir)
}

/// Downloads the lightweight `kws-gigaspeech-3.3m` wake-word model if missing (`W1`).
pub async fn ensure_kws_models_with_progress<F>(
    models_dir: &Path,
    on_progress: F,
) -> Result<PathBuf, AiError>
where
    F: FnMut(u64, Option<u64>),
{
    let dir = kws_model_dir(models_dir);
    let ready = ["encoder.onnx", "decoder.onnx", "joiner.onnx", "tokens.txt"]
        .iter()
        .all(|f| dir.join(f).is_file());
    if !ready {
        download_and_extract_tar_bz2(KWS_TAR_URL, &dir, map_kws_entry, on_progress).await?;
    }
    Ok(dir)
}

pub async fn ensure_kws_models(models_dir: &Path) -> Result<PathBuf, AiError> {
    ensure_kws_models_with_progress(models_dir, |_, _| {}).await
}

/// Greedily encodes a wake phrase into space-separated BPE tokens using `tokens.txt` (`W1`).
pub fn compile_bpe_keyword(phrase: &str, tokens_content: &str) -> String {
    let vocab: std::collections::HashSet<&str> = tokens_content
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    let mut out = Vec::new();
    for word in phrase.to_ascii_uppercase().split_whitespace() {
        let prefixed = format!("▁{word}");
        let mut chars: Vec<char> = prefixed.chars().collect();
        let mut idx = 0usize;
        while idx < chars.len() {
            let mut matched = None;
            for end in (idx + 1..=chars.len()).rev() {
                let cand: String = chars[idx..end].iter().collect();
                if vocab.contains(cand.as_str()) {
                    matched = Some((end, cand));
                    break;
                }
            }
            if let Some((next_idx, tok)) = matched {
                out.push(tok);
                idx = next_idx;
            } else {
                idx += 1;
            }
        }
        let _ = &mut chars;
    }
    out.join(" ")
}

pub fn streaming_stt_dir(models_dir: &Path) -> PathBuf {
    models_dir.join("zipformer-en-20m")
}

pub async fn ensure_streaming_stt_models(models_dir: &Path) -> Result<PathBuf, AiError> {
    let dir = streaming_stt_dir(models_dir);
    for file in [
        STREAMING_ENCODER_FILE,
        STREAMING_DECODER_FILE,
        STREAMING_JOINER_FILE,
        STREAMING_TOKENS_FILE,
    ] {
        let url = format!("{STREAMING_STT_BASE_URL}/{file}");
        download_file_if_missing(&url, &dir.join(file)).await?;
    }
    Ok(dir)
}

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

/// Downloads `url` to `dest` atomically via a `.part` file if `dest` does not exist,
/// reporting `(bytes_received, total_bytes)` progress.
pub async fn download_file_with_progress<F>(
    url: &str,
    dest: &Path,
    mut on_progress: F,
) -> Result<(), AiError>
where
    F: FnMut(u64, Option<u64>),
{
    if dest.is_file() {
        let len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(1);
        on_progress(len, Some(len));
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AiError::Provider(e.to_string()))?;
    }
    let part = dest.with_extension("part");
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(120))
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
    let total = resp.content_length();
    use futures_util::StreamExt;
    use std::io::Write;
    let mut file = std::fs::File::create(&part).map_err(|e| AiError::Provider(e.to_string()))?;
    let mut stream = resp.bytes_stream();
    let mut received: u64 = 0;
    let mut last_emit: u64 = 0;
    on_progress(0, total);
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| AiError::Provider(e.to_string()))?;
        file.write_all(&bytes)
            .map_err(|e| AiError::Provider(e.to_string()))?;
        received = received.saturating_add(bytes.len() as u64);
        if received.saturating_sub(last_emit) >= 65_536 || total.is_some_and(|t| received >= t) {
            last_emit = received;
            on_progress(received, total);
        }
    }
    on_progress(received, total.or(Some(received)));
    file.flush()
        .map_err(|e| AiError::Provider(e.to_string()))?;
    drop(file);
    std::fs::rename(&part, dest).map_err(|e| AiError::Provider(e.to_string()))?;
    Ok(())
}

/// Downloads `url` to `dest` atomically via a `.part` file if `dest` does not exist.
pub async fn download_file_if_missing(url: &str, dest: &Path) -> Result<(), AiError> {
    download_file_with_progress(url, dest, |_, _| {}).await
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
            let ctx = whisper_rs::WhisperContext::new_with_params(
                model_path,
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
            params.set_n_threads(4);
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

            if !model_path.is_file() || !voice_path.is_file() || !dll_path.is_file() {
                return Err(AiError::Provider(
                    "Kokoro-82M model, voice, or onnxruntime.dll missing in %APPDATA%/MiniJarvis/models".into(),
                ));
            }

            static ORT_ENV: std::sync::OnceLock<std::sync::Arc<ort::environment::Environment>> =
                std::sync::OnceLock::new();
            let env = if let Some(existing) = ORT_ENV.get() {
                existing.clone()
            } else {
                let built = ort::init_from(&dll_path)
                    .map_err(|e| AiError::Provider(e.to_string()))?
                    .build()
                    .map_err(|e| AiError::Provider(e.to_string()))?;
                let _ = ORT_ENV.set(built.clone());
                built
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

/// `S1-A3` commit policy: commits only words stable across consecutive decodes; never backspaces.
#[derive(Debug, Default)]
pub struct StreamingCommitter {
    committed_word_count: usize,
    prev_words: Vec<String>,
    need_leading_space: bool,
}

impl StreamingCommitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the latest partial transcript from the current utterance and returns newly committed text.
    pub fn on_partial(&mut self, current_text: &str) -> String {
        let cur_words: Vec<String> = current_text
            .split_whitespace()
            .map(ToString::to_string)
            .collect();

        // Hold back the trailing word while the speaker may still be mid-word.
        let max_stable = cur_words.len().saturating_sub(1);
        let common = self
            .prev_words
            .iter()
            .zip(cur_words.iter())
            .take(max_stable)
            .take_while(|(a, b)| a == b)
            .count();

        let mut delta = String::new();
        if common > self.committed_word_count {
            for word in &cur_words[self.committed_word_count..common] {
                if self.need_leading_space {
                    delta.push(' ');
                }
                delta.push_str(word);
                self.need_leading_space = true;
            }
            self.committed_word_count = common;
        }
        self.prev_words = cur_words;
        delta
    }

    /// Flushes any remaining uncommitted tail words on endpoint or stop, then resets utterance counters.
    pub fn flush_utterance(&mut self, final_text: &str) -> String {
        let cur_words: Vec<String> = final_text
            .split_whitespace()
            .map(ToString::to_string)
            .collect();
        let mut delta = String::new();
        if cur_words.len() > self.committed_word_count {
            for word in &cur_words[self.committed_word_count..] {
                if self.need_leading_space {
                    delta.push(' ');
                }
                delta.push_str(word);
                self.need_leading_space = true;
            }
        }
        self.committed_word_count = 0;
        self.prev_words.clear();
        delta
    }
}

/// Live streaming transducer STT engine powered by `sherpa-onnx`.
pub struct StreamingSttEngine {
    #[cfg(feature = "streaming-stt")]
    recognizer: sherpa_onnx::OnlineRecognizer,
}

impl StreamingSttEngine {
    pub fn load(model_dir: &Path) -> Result<Self, AiError> {
        #[cfg(feature = "streaming-stt")]
        {
            let encoder = model_dir.join(STREAMING_ENCODER_FILE);
            let decoder = model_dir.join(STREAMING_DECODER_FILE);
            let joiner = model_dir.join(STREAMING_JOINER_FILE);
            let tokens = model_dir.join(STREAMING_TOKENS_FILE);
            for p in [&encoder, &decoder, &joiner, &tokens] {
                if !p.is_file() {
                    return Err(AiError::Provider(format!(
                        "Streaming STT file missing: {}",
                        p.display()
                    )));
                }
            }
            let mut config = sherpa_onnx::OnlineRecognizerConfig::default();
            config.feat_config.sample_rate = 16_000;
            config.feat_config.feature_dim = 80;
            config.model_config.transducer.encoder = Some(encoder.to_string_lossy().into_owned());
            config.model_config.transducer.decoder = Some(decoder.to_string_lossy().into_owned());
            config.model_config.transducer.joiner = Some(joiner.to_string_lossy().into_owned());
            config.model_config.tokens = Some(tokens.to_string_lossy().into_owned());
            config.model_config.num_threads = 2;
            config.model_config.provider = Some("cpu".to_string());
            config.model_config.debug = false;
            config.decoding_method = Some("greedy_search".to_string());
            config.enable_endpoint = true;
            config.rule1_min_trailing_silence = 2.4;
            config.rule2_min_trailing_silence = 1.2;
            config.rule3_min_utterance_length = 20.0;

            let recognizer = sherpa_onnx::OnlineRecognizer::create(&config).ok_or_else(|| {
                AiError::Provider("sherpa-onnx OnlineRecognizer::create failed".into())
            })?;
            Ok(Self { recognizer })
        }
        #[cfg(not(feature = "streaming-stt"))]
        {
            let _ = model_dir;
            Err(AiError::Provider("streaming-stt feature is not enabled".into()))
        }
    }

    #[cfg(feature = "streaming-stt")]
    pub fn create_stream(&self) -> sherpa_onnx::OnlineStream {
        self.recognizer.create_stream()
    }

    #[cfg(feature = "streaming-stt")]
    pub fn decode_chunk(&self, stream: &sherpa_onnx::OnlineStream, samples_16k: &[f32]) -> (String, bool) {
        if !samples_16k.is_empty() {
            stream.accept_waveform(16_000, samples_16k);
        }
        while self.recognizer.is_ready(stream) {
            self.recognizer.decode(stream);
        }
        let text = self
            .recognizer
            .get_result(stream)
            .map(|r| r.text)
            .unwrap_or_default();
        let endpoint = self.recognizer.is_endpoint(stream);
        (text, endpoint)
    }

    #[cfg(feature = "streaming-stt")]
    pub fn finish_stream(&self, stream: &sherpa_onnx::OnlineStream) -> String {
        stream.input_finished();
        while self.recognizer.is_ready(stream) {
            self.recognizer.decode(stream);
        }
        self.recognizer
            .get_result(stream)
            .map(|r| r.text)
            .unwrap_or_default()
    }

    #[cfg(feature = "streaming-stt")]
    pub fn reset_stream(&self, stream: &sherpa_onnx::OnlineStream) {
        self.recognizer.reset(stream);
    }
}

/// High-accuracy offline Parakeet CTC 1.1B STT engine powered by `sherpa-onnx` (`nus-companion` pattern).
pub struct ParakeetOfflineEngine {
    #[cfg(feature = "streaming-stt")]
    recognizer: sherpa_onnx::OfflineRecognizer,
}

impl ParakeetOfflineEngine {
    pub fn load(model_dir: &Path) -> Result<Self, AiError> {
        #[cfg(feature = "streaming-stt")]
        {
            let encoder = model_dir.join("encoder.int8.onnx");
            let decoder = model_dir.join("decoder.int8.onnx");
            let joiner = model_dir.join("joiner.int8.onnx");
            let tokens = model_dir.join("tokens.txt");
            for p in [&encoder, &decoder, &joiner, &tokens] {
                if !p.is_file() {
                    return Err(AiError::Provider(format!(
                        "Parakeet model file missing: {}",
                        p.display()
                    )));
                }
            }
            let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
            config.feat_config.sample_rate = 16_000;
            config.feat_config.feature_dim = 80;
            config.model_config.transducer.encoder = Some(encoder.to_string_lossy().into_owned());
            config.model_config.transducer.decoder = Some(decoder.to_string_lossy().into_owned());
            config.model_config.transducer.joiner = Some(joiner.to_string_lossy().into_owned());
            config.model_config.tokens = Some(tokens.to_string_lossy().into_owned());
            config.model_config.model_type = Some("nemo_transducer".to_string());
            config.model_config.num_threads = 2;
            config.model_config.provider = Some("cpu".to_string());
            config.model_config.debug = false;
            config.decoding_method = Some("greedy_search".to_string());

            let recognizer = sherpa_onnx::OfflineRecognizer::create(&config).ok_or_else(|| {
                AiError::Provider("sherpa-onnx OfflineRecognizer::create failed".into())
            })?;
            Ok(Self { recognizer })
        }
        #[cfg(not(feature = "streaming-stt"))]
        {
            let _ = model_dir;
            Err(AiError::Provider("streaming-stt feature is not enabled".into()))
        }
    }

    pub fn transcribe_16k(&self, samples_16k: &[f32]) -> Result<String, AiError> {
        if samples_16k.len() < 400 {
            return Ok(String::new());
        }
        #[cfg(feature = "streaming-stt")]
        {
            let clean: Vec<f32> = samples_16k
                .iter()
                .map(|&s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 })
                .collect();
            let stream = self.recognizer.create_stream();
            stream.accept_waveform(16_000, &clean);
            self.recognizer.decode(&stream);
            let text = stream
                .get_result()
                .map(|r| r.text.trim().to_string())
                .unwrap_or_default();
            Ok(text)
        }
        #[cfg(not(feature = "streaming-stt"))]
        {
            Ok(String::new())
        }
    }
}

/// Local open-vocabulary keyword spotter for `"Hey Pokey"` (`W1-A1`, `W1-A2`).
pub struct WakeWordEngine {
    #[cfg(feature = "streaming-stt")]
    kws: sherpa_onnx::KeywordSpotter,
}

impl WakeWordEngine {
    pub fn load(kws_dir: &Path) -> Result<Self, AiError> {
        #[cfg(feature = "streaming-stt")]
        {
            let encoder = kws_dir.join("encoder.onnx");
            let decoder = kws_dir.join("decoder.onnx");
            let joiner = kws_dir.join("joiner.onnx");
            let tokens = kws_dir.join("tokens.txt");
            let keywords_file = kws_dir.join("keywords.txt");
            for p in [&encoder, &decoder, &joiner, &tokens] {
                if !p.is_file() {
                    return Err(AiError::Provider(format!(
                        "Wake word model file missing: {}",
                        p.display()
                    )));
                }
            }
            let existing_kw = std::fs::read_to_string(&keywords_file).unwrap_or_default();
            let needs_rewrite = !keywords_file.is_file()
                || existing_kw.contains("@HEY POKEY")
                || !existing_kw.contains("#0.08")
                || existing_kw.starts_with('\u{feff}')
                || existing_kw.trim().is_empty();
            if needs_rewrite
                && let Ok(tok_raw) = std::fs::read_to_string(&tokens)
            {
                let mut lines = Vec::new();
                for phrase in [
                    "HEY POKEY",
                    "HEY POKI",
                    "HEY POKEE",
                    "HAY POKEY",
                    "HEY POGI",
                    "HEY POCKY",
                    "OK POKEY",
                ] {
                    let bpe = compile_bpe_keyword(phrase, &tok_raw);
                    if !bpe.is_empty() {
                        lines.push(format!("{bpe} :2.2 #0.08 @HEY_POKEY"));
                    }
                }
                if !lines.is_empty() {
                    let _ = std::fs::write(&keywords_file, format!("{}\n", lines.join("\n")));
                }
            }
            let mut config = sherpa_onnx::KeywordSpotterConfig::default();
            config.model_config.transducer.encoder = Some(encoder.to_string_lossy().into_owned());
            config.model_config.transducer.decoder = Some(decoder.to_string_lossy().into_owned());
            config.model_config.transducer.joiner = Some(joiner.to_string_lossy().into_owned());
            config.model_config.tokens = Some(tokens.to_string_lossy().into_owned());
            config.model_config.num_threads = 1;
            config.model_config.provider = Some("cpu".to_string());
            config.keywords_score = 2.2;
            config.keywords_threshold = 0.08;
            config.keywords_file = Some(keywords_file.to_string_lossy().into_owned());

            let kws = sherpa_onnx::KeywordSpotter::create(&config).ok_or_else(|| {
                AiError::Provider("sherpa-onnx KeywordSpotter::create failed".into())
            })?;
            Ok(Self { kws })
        }
        #[cfg(not(feature = "streaming-stt"))]
        {
            let _ = kws_dir;
            Err(AiError::Provider("streaming-stt feature is not enabled".into()))
        }
    }

    #[cfg(feature = "streaming-stt")]
    pub fn create_stream(&self) -> sherpa_onnx::OnlineStream {
        self.kws.create_stream()
    }

    #[cfg(feature = "streaming-stt")]
    pub fn check_chunk(&self, stream: &sherpa_onnx::OnlineStream, samples_16k: &[f32]) -> bool {
        if !samples_16k.is_empty() {
            stream.accept_waveform(16_000, samples_16k);
        }
        while self.kws.is_ready(stream) {
            self.kws.decode(stream);
            if let Some(res) = self.kws.get_result(stream)
                && !res.keyword.is_empty()
            {
                self.kws.reset(stream);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_bpe_wake_phrase() {
        let tokens = "▁HEY 1\n▁PO 2\nKEY 3\n";
        assert_eq!(compile_bpe_keyword("hey pokey", tokens), "▁HEY ▁PO KEY");
    }

    #[test]
    fn committer_commits_stable_words_and_flushes_tail() {
        let mut c = StreamingCommitter::new();
        assert_eq!(c.on_partial("hel"), "");
        assert_eq!(c.on_partial("hello wor"), "");
        assert_eq!(c.on_partial("hello world"), "hello");
        assert_eq!(c.on_partial("hello world tod"), " world");
        assert_eq!(c.flush_utterance("hello world today"), " today");
    }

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
