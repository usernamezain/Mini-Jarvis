use loqui_g2p::{Dialect, G2p, OovFallback, UNKNOWN};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::PathBuf;

const SAMPLE_RATE: u32 = 24_000;
const STYLE_DIM: usize = 256;
const MAX_PHONEMES: usize = 510;

const SENTENCES: &[&str] = &[
    "Hello, I am Mini Jarvis, your desktop assistant.",
    "Dr. Okafor paid $240.",
    "Mr. Nguyen met Sarah Jenkins at 3:15 PM.",
    "Priya Nair emailed Francois Muller about the Q4 budget.",
    "Szymon Kowalski and Xi Jinping attended the summit.",
    "The GPU costs €1,299.99 or £1,099.50.",
    "Calculate 18.5% of $4,320.00 minus 15%.",
    "On Jan. 12, 2026, version 2.0.14 shipped.",
    "NASA's JPL team used CPU, GPU, and NVMe SSDs.",
    "Send the PDF via HTTPS to API v3.",
    "The file is 14.2 MB and takes 250ms at 24kHz.",
    "Connect to 192.168.1.42 on port 8080.",
    "Call +1-555-019-2834 ext. 402.",
    "Chapter IV covers the 1st, 2nd, and 3rd steps.",
    "Queen Elizabeth II visited in 1997.",
    "I'll read the book I read yesterday; don't lead with lead.",
    "Check https://github.com/potlakai/nus or mail ops@minijarvis.dev.",
    "Ctrl+Shift+T opens Win32 SendInput via FFI.",
    "Check %APPDATA%\\MiniJarvis\\models for ggml-base.en.",
    "He ran 5km in 21m 45s at 98.6°F.",
];

/// Lightweight text pre-normalizer for abbreviations, units, shortcuts, URLs, and Roman numerals.
fn normalize_for_tts(input: &str) -> String {
    let mut s = input
        .replace("Ctrl+", "Control ")
        .replace("Alt+", "Alt ")
        .replace("Shift+", "Shift ")
        .replace("Jan.", "January")
        .replace("ext.", "extension")
        .replace("°F", " degrees Fahrenheit")
        .replace("°C", " degrees Celsius")
        .replace("kHz", " kilohertz")
        .replace("MHz", " megahertz")
        .replace("km", " kilometers")
        .replace("ms", " milliseconds")
        .replace("https://", "H T T P S ")
        .replace("http://", "H T T P ")
        .replace("%APPDATA%", "app data")
        .replace(['\\', '/'], " ")
        .replace('@', " at ")
        .replace("II", "two")
        .replace("IV", "four");

    // Space out digits+m/s like "21m 45s"
    s = s.replace("21m ", "21 minutes ").replace("45s ", "45 seconds ");
    s
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let models_dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MiniJarvis")
        .join("models");

    let dll_path = models_dir.join("onnxruntime.dll");
    let model_path = models_dir.join("kokoro-v1.0.int8.onnx");
    let voice_path = models_dir.join("af_heart.bin");

    let env = ort::init_from(&dll_path)?.build()?;

    let vocab_raw: HashMap<String, i64> =
        serde_json::from_str(include_str!("../data/kokoro_vocab.json"))?;
    let vocab: HashMap<char, i64> = vocab_raw
        .into_iter()
        .filter_map(|(k, v)| Some((k.chars().next()?, v)))
        .collect();

    let voice_bytes = std::fs::read(&voice_path)?;
    let voice_pack: Vec<f32> = voice_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();

    let mut session = Session::builder(&env)?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(4)?
        .commit_from_file(&model_path)?;

    let g2p = G2p::new(Dialect::American, OovFallback::Neural)?;
    let out_dir = PathBuf::from("spike-output");
    std::fs::create_dir_all(&out_dir)?;

    for (idx, raw) in SENTENCES.iter().enumerate() {
        let norm = normalize_for_tts(raw);
        let phonemes = g2p.phonemize(&norm);
        let unk_count = phonemes.matches(UNKNOWN).count();

        let clipped: String = phonemes.chars().take(MAX_PHONEMES).collect();
        let count = clipped.chars().count().clamp(1, MAX_PHONEMES);
        let ids: Vec<i64> = std::iter::once(0)
            .chain(clipped.chars().filter_map(|c| vocab.get(&c).copied()))
            .chain(std::iter::once(0))
            .collect();

        let row = count - 1;
        let style_slice = &voice_pack[row * STYLE_DIM..(row + 1) * STYLE_DIM];

        let input_ids = Tensor::from_array(([1usize, ids.len()], ids.clone()))?;
        let style = Tensor::from_array(([1usize, STYLE_DIM], style_slice.to_vec()))?;
        let speed = Tensor::from_array(([1usize], vec![1.0f32]))?;

        let outputs = session.run(ort::inputs![
            "input_ids" => input_ids,
            "style" => style,
            "speed" => speed
        ])?;
        let (_, samples) = outputs["waveform"].try_extract_tensor::<f32>()?;

        let dur_s = samples.len() as f32 / SAMPLE_RATE as f32;
        let peak = samples.iter().copied().fold(0.0f32, |a, b| a.max(b.abs()));
        let rms = if samples.is_empty() {
            0.0
        } else {
            (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
        };

        let wav_path = out_dir.join(format!("s{:02}.wav", idx + 1));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav_path, spec)?;
        for &s in samples {
            let s16 = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer.write_sample(s16)?;
        }
        writer.finalize()?;

        println!(
            "S{:02} | ids={} | unk={} | dur={:.2}s | peak={:.3} | rms={:.3} | text={:?} | phonemes={:?}",
            idx + 1,
            ids.len(),
            unk_count,
            dur_s,
            peak,
            rms,
            raw,
            phonemes
        );
    }

    Ok(())
}
