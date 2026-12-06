//! Windows OS integration: monitor/DPI geometry, screen capture, typing injection, and app control.

use mini_jarvis_core::DockEdge;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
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

/// Monitor work area (`rcWork`, excluding taskbar) in physical pixels plus effective DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorWorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi: u32,
}

impl MonitorWorkArea {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(1)
    }
}

/// Window placement in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Queries the primary monitor dimensions via Win32 `GetSystemMetrics`.
pub fn primary_screen_size() -> ScreenSize {
    // SAFETY: `GetSystemMetrics` with `SM_CXSCREEN` / `SM_CYSCREEN` is thread-safe and has no pointer preconditions.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    ScreenSize { width, height }
}

/// Queries the primary monitor's work area (`rcWork`) and effective DPI.
pub fn primary_work_area() -> MonitorWorkArea {
    // SAFETY: `MonitorFromPoint` and `GetMonitorInfoW` operate on stack-initialized structs with `cbSize` set.
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: core::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            MonitorWorkArea {
                left: info.rcWork.left,
                top: info.rcWork.top,
                right: info.rcWork.right,
                bottom: info.rcWork.bottom,
                dpi: dpi_x.max(96),
            }
        } else {
            let s = primary_screen_size();
            MonitorWorkArea {
                left: 0,
                top: 0,
                right: s.width.max(800),
                bottom: s.height.max(600),
                dpi: 96,
            }
        }
    }
}

/// Computes physical window bounds for the mascot, guaranteed fully inside `work`.
pub fn mascot_window_bounds(
    work: &MonitorWorkArea,
    edge: DockEdge,
    vertical_ratio: f64,
    logical_width: i32,
    logical_height: i32,
) -> PhysicalRect {
    let scale = work.dpi.max(96) as f64 / 96.0;
    let phys_w = ((logical_width as f64) * scale).round() as i32;
    let phys_h = ((logical_height as f64) * scale).round() as i32;
    let width = phys_w.min(work.width()).max(1);
    let height = phys_h.min(work.height()).max(1);

    let x = match edge {
        DockEdge::Left => work.left,
        DockEdge::Right => work.right - width,
    };

    let ratio = if vertical_ratio.is_finite() {
        vertical_ratio.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let travel_y = (work.height() - height).max(0);
    let y = (work.top + (travel_y as f64 * ratio).round() as i32)
        .clamp(work.top, (work.bottom - height).max(work.top));

    PhysicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Computes physical window bounds for the `panel` adjacent to `mascot_rect`, clamped inside `work`.
pub fn panel_window_bounds(
    work: &MonitorWorkArea,
    mascot_rect: &PhysicalRect,
    edge: DockEdge,
    logical_width: i32,
    logical_height: i32,
) -> PhysicalRect {
    let scale = work.dpi.max(96) as f64 / 96.0;
    let width = ((logical_width as f64) * scale)
        .round()
        .clamp(1.0, work.width() as f64) as i32;
    let height = ((logical_height as f64) * scale)
        .round()
        .clamp(1.0, work.height() as f64) as i32;
    let gap = (12.0 * scale).round() as i32;

    let x = match edge {
        DockEdge::Right => (work.right - width - gap).max(work.left),
        DockEdge::Left => (work.left + gap).min((work.right - width).max(work.left)),
    };

    let mascot_center_y = mascot_rect.y + mascot_rect.height / 2;
    let ideal_y = mascot_center_y - height / 2;
    let y = ideal_y.clamp(work.top, (work.bottom - height).max(work.top));

    PhysicalRect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mascot_stays_inside_work_area_across_edges_and_dpi() {
        let work_150 = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
            dpi: 144,
        };
        let r = mascot_window_bounds(&work_150, DockEdge::Right, 0.5, 280, 140);
        assert_eq!(r.width, 420);
        assert_eq!(r.height, 210);
        assert_eq!(r.x + r.width, 1920);
        assert!(r.x >= work_150.left && r.x + r.width <= work_150.right);
        assert!(r.y >= work_150.top && r.y + r.height <= work_150.bottom);

        let l = mascot_window_bounds(&work_150, DockEdge::Left, 99.0, 280, 140);
        assert_eq!(l.x, 0);
        assert_eq!(l.y + l.height, 1032);
    }

    #[test]
    fn mascot_respects_secondary_monitor_offset() {
        let right_mon = MonitorWorkArea {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
            dpi: 96,
        };
        let r = mascot_window_bounds(&right_mon, DockEdge::Left, 0.0, 280, 140);
        assert_eq!(r.x, 1920);
        assert_eq!(r.y, 0);
    }

    #[test]
    fn panel_fits_inside_work_area_on_both_edges() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
            dpi: 144,
        };
        let mas = mascot_window_bounds(&work, DockEdge::Right, 0.5, 280, 140);
        let p = panel_window_bounds(&work, &mas, DockEdge::Right, 380, 560);
        assert!(p.x >= work.left && p.x + p.width <= work.right);
        assert!(p.y >= work.top && p.y + p.height <= work.bottom);
    }
}
