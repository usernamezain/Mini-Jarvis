//! Audio capture, voice activity detection, resampling, and TTS playback pipelines.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use thiserror::Error;

/// Errors produced by audio capture or playback.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("audio pipeline not yet initialized: {0}")]
    Uninitialized(String),
    #[error("no audio device available: {0}")]
    NoDevice(String),
    #[error("audio stream error: {0}")]
    Stream(String),
}

/// Checks whether the audio subsystem is available.
pub fn pipeline_ready() -> bool {
    #[cfg(feature = "audio-io")]
    {
        let _ = cpal::available_hosts();
    }
    true
}

/// Converts interleaved `channels`-channel PCM at `src_rate` Hz to 16 kHz mono `f32`.
pub fn resample_to_16k_mono(samples: &[f32], src_rate: u32, channels: u16) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 || channels == 0 {
        return Vec::new();
    }
    let ch = channels as usize;
    let frame_count = samples.len() / ch;
    if frame_count == 0 {
        return Vec::new();
    }
    let mut mono = Vec::with_capacity(frame_count);
    for frame in samples.chunks_exact(ch) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum / ch as f32);
    }
    if src_rate == 16_000 {
        return mono;
    }
    let out_len = ((frame_count as f64) * 16_000.0 / (src_rate as f64)).round() as usize;
    if out_len == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(out_len);
    let ratio = src_rate as f64 / 16_000.0;
    for i in 0..out_len {
        let src_pos = (i as f64) * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = mono.get(idx).copied().unwrap_or(0.0);
        let s1 = mono.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// Trims leading and trailing silence below `threshold` RMS (with 160ms padding) at 16 kHz.
pub fn trim_silence_vad(samples_16k: &[f32], threshold: f32) -> &[f32] {
    if samples_16k.is_empty() {
        return samples_16k;
    }
    const WIN: usize = 320; // 20ms @ 16kHz
    const PAD: usize = 2560; // 160ms
    let mut first_active = None;
    let mut last_active = 0usize;
    for (idx, chunk) in samples_16k.chunks(WIN).enumerate() {
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        if rms >= threshold {
            if first_active.is_none() {
                first_active = Some(idx * WIN);
            }
            last_active = ((idx + 1) * WIN).min(samples_16k.len());
        }
    }
    match first_active {
        Some(start) => {
            let s = start.saturating_sub(PAD);
            let e = (last_active + PAD).min(samples_16k.len());
            &samples_16k[s..e]
        }
        None => &[],
    }
}

/// Live microphone recorder capturing WASAPI input on Windows.
pub struct MicRecorder {
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    channels: u16,
    device_name: String,
    rms_bits: Arc<AtomicU32>,
    #[cfg(feature = "audio-io")]
    _stream: cpal::Stream,
}

impl MicRecorder {
    /// Starts capturing audio from the default input device.
    pub fn start() -> Result<Self, AudioError> {
        #[cfg(feature = "audio-io")]
        {
            use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
            let host = cpal::default_host();
            let device = host
                .default_input_device()
                .ok_or_else(|| AudioError::NoDevice("no default microphone found".into()))?;
            let device_name = device.name().unwrap_or_else(|_| "Default Mic".to_string());
            let config = device
                .default_input_config()
                .map_err(|e| AudioError::Stream(e.to_string()))?;
            let sample_rate = config.sample_rate();
            let channels = config.channels();
            let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(
                sample_rate as usize * 10,
            )));
            let rms_bits = Arc::new(AtomicU32::new(0));
            let samples_cb = samples.clone();
            let rms_cb = rms_bits.clone();

            let err_fn = |err| {
                eprintln!("[audio] input stream error: {err}");
            };

            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => device.build_input_stream(
                    config.into(),
                    move |data: &[f32], _| {
                        push_f32_samples(&samples_cb, &rms_cb, data);
                    },
                    err_fn,
                    None,
                ),
                cpal::SampleFormat::I16 => device.build_input_stream(
                    config.into(),
                    move |data: &[i16], _| {
                        let converted: Vec<f32> =
                            data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                        push_f32_samples(&samples_cb, &rms_cb, &converted);
                    },
                    err_fn,
                    None,
                ),
                cpal::SampleFormat::U16 => device.build_input_stream(
                    config.into(),
                    move |data: &[u16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 - 32768.0) / 32768.0)
                            .collect();
                        push_f32_samples(&samples_cb, &rms_cb, &converted);
                    },
                    err_fn,
                    None,
                ),
                other => {
                    return Err(AudioError::Stream(format!(
                        "unsupported input sample format: {other:?}"
                    )));
                }
            }
            .map_err(|e| AudioError::Stream(e.to_string()))?;

            stream
                .play()
                .map_err(|e| AudioError::Stream(e.to_string()))?;

            Ok(Self {
                samples,
                sample_rate,
                channels,
                device_name,
                rms_bits,
                _stream: stream,
            })
        }
        #[cfg(not(feature = "audio-io"))]
        {
            let _ = (&self_dummy_guard(),);
            Err(AudioError::Uninitialized(
                "audio-io feature is disabled".into(),
            ))
        }
    }

    /// Returns the most recent microphone RMS amplitude (`0.0..=1.0`).
    pub fn live_rms(&self) -> f32 {
        f32::from_bits(self.rms_bits.load(Ordering::Relaxed))
    }

    /// Returns the active Windows microphone device name.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Stops recording and returns 16 kHz mono PCM ready for Whisper.
    pub fn stop_and_take_16k_mono(self) -> Vec<f32> {
        let raw = self
            .samples
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        resample_to_16k_mono(&raw, self.sample_rate, self.channels)
    }

    /// Drains newly captured audio frames since the last call and returns 16 kHz mono PCM (`S1`).
    pub fn take_new_16k_mono(&self) -> Vec<f32> {
        let ch = self.channels.max(1) as usize;
        let raw = self
            .samples
            .lock()
            .map(|mut g| {
                let complete = (g.len() / ch) * ch;
                if complete == 0 {
                    Vec::new()
                } else {
                    g.drain(..complete).collect()
                }
            })
            .unwrap_or_default();
        resample_to_16k_mono(&raw, self.sample_rate, self.channels)
    }
}

#[cfg(not(feature = "audio-io"))]
fn self_dummy_guard() {}

#[cfg(feature = "audio-io")]
fn push_f32_samples(
    samples: &Arc<Mutex<Vec<f32>>>,
    rms_bits: &Arc<AtomicU32>,
    data: &[f32],
) {
    if data.is_empty() {
        return;
    }
    let rms = (data.iter().map(|s| s * s).sum::<f32>() / data.len() as f32)
        .sqrt()
        .clamp(0.0, 1.0);
    rms_bits.store(rms.to_bits(), Ordering::Relaxed);
    if let Ok(mut guard) = samples.lock() {
        guard.extend_from_slice(data);
    }
}

/// Plays 24 kHz mono `f32` PCM on the default output device, stopping immediately if `cancel` becomes `true`.
pub fn play_pcm_24k_mono(samples_24k: &[f32], cancel: &AtomicBool) -> Result<(), AudioError> {
    if samples_24k.is_empty() {
        return Ok(());
    }
    #[cfg(feature = "audio-io")]
    {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::NoDevice("no default output device found".into()))?;
        let config = device
            .default_output_config()
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        let out_rate = config.sample_rate();
        let out_channels = config.channels() as usize;

        // Resample 24kHz -> out_rate
        let resampled = if out_rate == 24_000 {
            samples_24k.to_vec()
        } else {
            let out_len =
                ((samples_24k.len() as f64) * (out_rate as f64) / 24_000.0).round() as usize;
            let ratio = 24_000.0 / (out_rate as f64);
            let mut out = Vec::with_capacity(out_len);
            for i in 0..out_len {
                let pos = (i as f64) * ratio;
                let idx = pos.floor() as usize;
                let frac = (pos - idx as f64) as f32;
                let s0 = samples_24k.get(idx).copied().unwrap_or(0.0);
                let s1 = samples_24k.get(idx + 1).copied().unwrap_or(s0);
                out.push(s0 + (s1 - s0) * frac);
            }
            out
        };

        let cursor = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let cursor_cb = cursor.clone();
        let done_cb = done.clone();
        let buf = Arc::new(resampled);
        let buf_cb = buf.clone();

        let err_fn = |err| {
            eprintln!("[audio] output stream error: {err}");
        };

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config.into(),
                move |out: &mut [f32], _| {
                    let mut pos = cursor_cb.load(Ordering::Relaxed);
                    for frame in out.chunks_mut(out_channels) {
                        let v = buf_cb.get(pos).copied().unwrap_or(0.0);
                        for ch in frame.iter_mut() {
                            *ch = v;
                        }
                        if pos < buf_cb.len() {
                            pos += 1;
                        }
                    }
                    cursor_cb.store(pos, Ordering::Relaxed);
                    if pos >= buf_cb.len() {
                        done_cb.store(true, Ordering::Relaxed);
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                config.into(),
                move |out: &mut [i16], _| {
                    let mut pos = cursor_cb.load(Ordering::Relaxed);
                    for frame in out.chunks_mut(out_channels) {
                        let v = (buf_cb.get(pos).copied().unwrap_or(0.0).clamp(-1.0, 1.0)
                            * i16::MAX as f32) as i16;
                        for ch in frame.iter_mut() {
                            *ch = v;
                        }
                        if pos < buf_cb.len() {
                            pos += 1;
                        }
                    }
                    cursor_cb.store(pos, Ordering::Relaxed);
                    if pos >= buf_cb.len() {
                        done_cb.store(true, Ordering::Relaxed);
                    }
                },
                err_fn,
                None,
            ),
            other => {
                return Err(AudioError::Stream(format!(
                    "unsupported output sample format: {other:?}"
                )));
            }
        }
        .map_err(|e| AudioError::Stream(e.to_string()))?;

        stream
            .play()
            .map_err(|e| AudioError::Stream(e.to_string()))?;

        while !done.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(())
    }
    #[cfg(not(feature = "audio-io"))]
    {
        let _ = cancel;
        Err(AudioError::Uninitialized(
            "audio-io feature is disabled".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_stereo_to_16k_mono() {
        // 4800 stereo frames = 0.1s @ 48kHz -> 1600 mono frames @ 16kHz
        let mut stereo = Vec::with_capacity(4800 * 2);
        for i in 0..4800 {
            let v = (i as f32 / 4800.0) * 0.5;
            stereo.push(v);
            stereo.push(v);
        }
        let out = resample_to_16k_mono(&stereo, 48_000, 2);
        assert_eq!(out.len(), 1600);
        assert!(out[0].abs() < 0.01);
        assert!((out[1599] - 0.5).abs() < 0.02);
    }

    #[test]
    fn trims_leading_and_trailing_silence() {
        let mut audio = vec![0.0f32; 16_000];
        for s in &mut audio[4800..9600] {
            *s = 0.25;
        }
        let trimmed = trim_silence_vad(&audio, 0.02);
        assert!(trimmed.len() < audio.len());
        assert!(trimmed.len() >= 4800);
    }
}
