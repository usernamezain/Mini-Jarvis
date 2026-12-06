//! Core configuration, secret management, and shared state for Mini Jarvis.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

/// Shared error type across Mini Jarvis backend crates.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Screen edge where the half-docked mascot rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}

/// Persisted non-secret user configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub dock_edge: DockEdge,
    pub panel_idle_destroy_secs: u64,
    pub model_idle_unload_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Right,
            panel_idle_destroy_secs: 60,
            model_idle_unload_secs: 120,
        }
    }
}

/// Returns `%APPDATA%/MiniJarvis/models` (or fallback relative path if `APPDATA` is unset).
pub fn models_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MiniJarvis").join("models")
}
