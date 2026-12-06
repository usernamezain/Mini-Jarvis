//! Windows OS integration: monitor/DPI geometry, screen capture, typing injection, and app control.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

/// Errors from Win32 / UIA OS control operations.
#[derive(Debug, Error)]
pub enum OsControlError {
    #[error("win32 operation failed: {0}")]
    Win32(String),
    #[error("target window is elevated; typing into admin windows is blocked")]
    ElevatedTarget,
}

/// Primary screen dimensions in physical pixels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScreenSize {
    pub width: i32,
    pub height: i32,
}

/// Queries the primary monitor dimensions via Win32 `GetSystemMetrics`.
pub fn primary_screen_size() -> ScreenSize {
    // SAFETY: `GetSystemMetrics` with `SM_CXSCREEN` / `SM_CYSCREEN` is thread-safe and has no pointer preconditions.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    ScreenSize { width, height }
}
