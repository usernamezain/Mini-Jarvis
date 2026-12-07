//! Core configuration, secret management, and shared state for Mini Jarvis.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

const KEYRING_SERVICE: &str = "com.minijarvis.app";

/// Shared error type across Mini Jarvis backend crates.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("credential store error: {0}")]
    Keyring(String),
}

/// Screen edge where the half-docked mascot rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Left,
    #[default]
    Right,
}

/// Persisted non-secret user configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub dock_edge: DockEdge,
    pub vertical_ratio: f64,
    pub muted: bool,
    pub active_provider: String,
    pub gemini_model: String,
    pub groq_model: String,
    pub toggle_hotkey: String,
    pub dictate_hotkey: String,
    pub ask_hotkey: String,
    pub do_hotkey: String,
    pub capture_hotkey: String,
    pub app_allow_list: Vec<String>,
    pub auto_close_allowed_apps: Vec<String>,
    pub theme: String,
    pub typing_delay_ms: u64,
    pub accurate_dictation_mode: bool,
    pub wake_word_enabled: bool,
    pub mic_device_id: String,
    pub auto_update: bool,
    pub auto_speak_responses: bool,
    pub kokoro_voice: String,
    pub appear_ms: u64,
    pub disappear_ms: u64,
    pub result_stay_secs: f64,
    pub answer_stay_secs: f64,
    pub menu_stay_secs: f64,
    pub panel_w: i32,
    pub panel_h: i32,
    pub do_w: i32,
    pub do_h: i32,
    pub settings_w: i32,
    pub settings_h: i32,
    pub notes_w: i32,
    pub notes_h: i32,
    pub panel_idle_destroy_secs: u64,
    pub model_idle_unload_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Right,
            vertical_ratio: 0.5,
            muted: false,
            active_provider: "gemini".to_string(),
            gemini_model: "gemini-3.5-flash-lite".to_string(),
            groq_model: "llama-3.1-8b-instant".to_string(),
            toggle_hotkey: "CommandOrControl+Shift+Space".to_string(),
            dictate_hotkey: "CommandOrControl+Alt+D".to_string(),
            ask_hotkey: "CommandOrControl+Shift+A".to_string(),
            do_hotkey: "CommandOrControl+Shift+K".to_string(),
            capture_hotkey: "CommandOrControl+Shift+S".to_string(),
            app_allow_list: Vec::new(),
            auto_close_allowed_apps: Vec::new(),
            theme: "dark".to_string(),
            typing_delay_ms: 18,
            accurate_dictation_mode: false,
            wake_word_enabled: false,
            mic_device_id: String::new(),
            auto_update: false,
            auto_speak_responses: false,
            kokoro_voice: "af_heart".to_string(),
            appear_ms: 450,
            disappear_ms: 180,
            result_stay_secs: 1.7,
            answer_stay_secs: 0.0,
            menu_stay_secs: 5.0,
            panel_w: 360,
            panel_h: 310,
            do_w: 340,
            do_h: 220,
            settings_w: 430,
            settings_h: 560,
            notes_w: 540,
            notes_h: 440,
            panel_idle_destroy_secs: 60,
            model_idle_unload_secs: 120,
        }
    }
}

impl AppConfig {
    /// Clamps configurable ratios, models, shortcuts, and allow-list entries to safe bounds.
    pub fn sanitized(mut self) -> Self {
        if !self.vertical_ratio.is_finite() {
            self.vertical_ratio = 0.5;
        }
        self.vertical_ratio = self.vertical_ratio.clamp(0.0, 1.0);
        if self.active_provider != "gemini" && self.active_provider != "groq" {
            self.active_provider = "gemini".to_string();
        }
        if self.gemini_model.trim().is_empty() {
            self.gemini_model = "gemini-3.5-flash-lite".to_string();
        } else {
            self.gemini_model = self.gemini_model.trim().to_string();
        }
        if self.groq_model.trim().is_empty() {
            self.groq_model = "llama-3.1-8b-instant".to_string();
        } else {
            self.groq_model = self.groq_model.trim().to_string();
        }
        self.toggle_hotkey = self.toggle_hotkey.trim().to_string();
        self.dictate_hotkey = self.dictate_hotkey.trim().to_string();
        self.ask_hotkey = self.ask_hotkey.trim().to_string();
        self.do_hotkey = self.do_hotkey.trim().to_string();
        self.capture_hotkey = self.capture_hotkey.trim().to_string();
        self.app_allow_list = self
            .app_allow_list
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.auto_close_allowed_apps = self
            .auto_close_allowed_apps
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if self.theme != "dark" && self.theme != "midnight" && self.theme != "oled" {
            self.theme = "dark".to_string();
        }
        self.typing_delay_ms = self.typing_delay_ms.min(100);
        self.appear_ms = self.appear_ms.clamp(150, 900);
        self.disappear_ms = self.disappear_ms.clamp(80, 600);
        if !self.result_stay_secs.is_finite() {
            self.result_stay_secs = 1.7;
        }
        self.result_stay_secs = self.result_stay_secs.clamp(0.5, 10.0);
        if !self.answer_stay_secs.is_finite() {
            self.answer_stay_secs = 0.0;
        }
        self.answer_stay_secs = self.answer_stay_secs.clamp(0.0, 30.0);
        if !self.menu_stay_secs.is_finite() {
            self.menu_stay_secs = 5.0;
        }
        self.menu_stay_secs = self.menu_stay_secs.clamp(0.0, 10.0);
        self.panel_w = self.panel_w.clamp(280, 900);
        self.panel_h = self.panel_h.clamp(220, 900);
        self.do_w = self.do_w.clamp(280, 900);
        self.do_h = self.do_h.clamp(180, 700);
        self.settings_w = self.settings_w.clamp(360, 1000);
        self.settings_h = self.settings_h.clamp(400, 1000);
        self.notes_w = self.notes_w.clamp(360, 1200);
        self.notes_h = self.notes_h.clamp(300, 1000);
        self.mic_device_id = self.mic_device_id.trim().to_string();
        if self.kokoro_voice.trim().is_empty() {
            self.kokoro_voice = "af_heart".to_string();
        } else {
            self.kokoro_voice = self.kokoro_voice.trim().to_string();
        }
        self
    }
}

fn normalize_shortcut(s: &str) -> String {
    let mut parts: Vec<String> = s
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .map(|p| match p.as_str() {
            "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => "commandorcontrol".to_string(),
            other => other.to_string(),
        })
        .collect();
    parts.sort();
    parts.join("+")
}

/// Detects duplicate/conflicting global shortcut chords in `cfg`.
pub fn shortcut_conflicts(cfg: &AppConfig) -> Vec<String> {
    let entries = [
        ("Toggle Menu", cfg.toggle_hotkey.as_str()),
        ("Dictate", cfg.dictate_hotkey.as_str()),
        ("Ask", cfg.ask_hotkey.as_str()),
        ("Do", cfg.do_hotkey.as_str()),
        ("Capture", cfg.capture_hotkey.as_str()),
    ];
    let mut seen: std::collections::HashMap<String, &'static str> = std::collections::HashMap::new();
    let mut conflicts = Vec::new();
    for (label, chord) in entries {
        let norm = normalize_shortcut(chord);
        if norm.is_empty() {
            continue;
        }
        if let Some(prev) = seen.get(&norm) {
            conflicts.push(format!("{prev} and {label} share '{chord}'"));
        } else {
            seen.insert(norm, label);
        }
    }
    conflicts
}

/// Returns `%APPDATA%/MiniJarvis` (or `.` fallback if `APPDATA` is unset).
pub fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MiniJarvis")
}

/// Returns `%APPDATA%/MiniJarvis/config.json`.
pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

/// Returns `%APPDATA%/MiniJarvis/models`.
pub fn models_dir() -> PathBuf {
    app_data_dir().join("models")
}

/// Loads `AppConfig` from `path`, returning `AppConfig::default()` if the file does not exist.
pub fn load_config_from(path: &Path) -> Result<AppConfig, CoreError> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let raw = std::fs::read_to_string(path)?;
    let cfg: AppConfig = serde_json::from_str(&raw)?;
    Ok(cfg.sanitized())
}

/// Saves `AppConfig` to `path`, creating parent directories as needed.
pub fn save_config_to(path: &Path, cfg: &AppConfig) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let clean = cfg.clone().sanitized();
    let json = serde_json::to_string_pretty(&clean)?;
    std::fs::write(path, json)?;
    Ok(())
}

fn keyring_account(provider: &str) -> Result<&'static str, CoreError> {
    match provider {
        "gemini" => Ok("gemini_api_key"),
        "groq" => Ok("groq_api_key"),
        other => Err(CoreError::Config(format!("unknown provider: {other}"))),
    }
}

/// Stores an API key in Windows Credential Manager (never logged or written to disk).
pub fn set_api_key(provider: &str, key: &str) -> Result<(), CoreError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return delete_api_key(provider);
    }
    let account = keyring_account(provider)?;
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| CoreError::Keyring(e.to_string()))?;
    entry
        .set_password(trimmed)
        .map_err(|e| CoreError::Keyring(e.to_string()))
}

/// Retrieves an API key from Windows Credential Manager (Rust-side only; never send to frontend).
pub fn get_api_key(provider: &str) -> Result<Option<String>, CoreError> {
    let account = keyring_account(provider)?;
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| CoreError::Keyring(e.to_string()))?;
    match entry.get_password() {
        Ok(pw) if !pw.trim().is_empty() => Ok(Some(pw)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(CoreError::Keyring(e.to_string())),
    }
}

/// Returns `true` if a non-empty key is stored in Windows Credential Manager for `provider`.
pub fn has_api_key(provider: &str) -> bool {
    matches!(get_api_key(provider), Ok(Some(_)))
}

/// Removes a stored API key from Windows Credential Manager.
pub fn delete_api_key(provider: &str) -> Result<(), CoreError> {
    let account = keyring_account(provider)?;
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| CoreError::Keyring(e.to_string()))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(CoreError::Keyring(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_sanitize() {
        let dir = std::env::temp_dir().join("mini_jarvis_core_test");
        let path = dir.join("config.json");
        let _ = std::fs::remove_file(&path);

        let def = load_config_from(&path).expect("missing file yields default");
        assert_eq!(def.dock_edge, DockEdge::Right);
        assert_eq!(def.vertical_ratio, 0.5);
        assert_eq!(def.active_provider, "gemini");

        let custom = AppConfig {
            dock_edge: DockEdge::Left,
            vertical_ratio: 1.75,
            muted: true,
            active_provider: "invalid".to_string(),
            ..AppConfig::default()
        };
        save_config_to(&path, &custom).expect("save succeeds");
        let loaded = load_config_from(&path).expect("load succeeds");
        assert_eq!(loaded.dock_edge, DockEdge::Left);
        assert_eq!(loaded.vertical_ratio, 1.0);
        assert!(loaded.muted);
        assert_eq!(loaded.active_provider, "gemini");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_keyring_provider() {
        assert!(set_api_key("openai", "sk-test").is_err());
        assert!(!has_api_key("openai"));
    }

    #[test]
    fn detects_shortcut_conflicts_case_insensitively() {
        let mut cfg = AppConfig::default();
        assert!(shortcut_conflicts(&cfg).is_empty());

        cfg.ask_hotkey = "ctrl+alt+d".to_string();
        let conflicts = shortcut_conflicts(&cfg);
        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].contains("Dictate"));
        assert!(conflicts[0].contains("Ask"));
    }
}
