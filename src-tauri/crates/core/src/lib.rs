//! Core configuration, secret management, and shared state for Mini Jarvis.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Shared error type across Mini Jarvis backend crates.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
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
    pub toggle_hotkey: String,
    pub panel_idle_destroy_secs: u64,
    pub model_idle_unload_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Right,
            vertical_ratio: 0.5,
            muted: false,
            toggle_hotkey: "CommandOrControl+Shift+Space".to_string(),
            panel_idle_destroy_secs: 60,
            model_idle_unload_secs: 120,
        }
    }
}

impl AppConfig {
    /// Clamps configurable ratios to safe bounds.
    pub fn sanitized(mut self) -> Self {
        if !self.vertical_ratio.is_finite() {
            self.vertical_ratio = 0.5;
        }
        self.vertical_ratio = self.vertical_ratio.clamp(0.0, 1.0);
        self
    }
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

        let custom = AppConfig {
            dock_edge: DockEdge::Left,
            vertical_ratio: 1.75,
            muted: true,
            ..AppConfig::default()
        };
        save_config_to(&path, &custom).expect("save succeeds");
        let loaded = load_config_from(&path).expect("load succeeds");
        assert_eq!(loaded.dock_edge, DockEdge::Left);
        assert_eq!(loaded.vertical_ratio, 1.0);
        assert!(loaded.muted);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
