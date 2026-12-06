//! Windows OS integration: monitor/DPI geometry, screen capture, typing injection, and app control.

use image::imageops::FilterType;
use image::{ImageFormat, RgbaImage};
use mini_jarvis_core::DockEdge;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use thiserror::Error;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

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

/// Raw RGBA screenshot of the entire Windows virtual desktop.
#[derive(Debug, Clone)]
pub struct CapturedScreen {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Captures the full virtual screen across all monitors via Win32 GDI `BitBlt`.
pub fn capture_virtual_screen() -> Result<CapturedScreen, OsControlError> {
    // SAFETY: Win32 GDI handles and `CreateDIBSection` buffer are checked for null/failure and released before return.
    unsafe {
        let origin_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let origin_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if width <= 0 || height <= 0 {
            return Err(OsControlError::Win32("invalid virtual screen size".into()));
        }

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err(OsControlError::Win32("GetDC(None) failed".into()));
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return Err(OsControlError::Win32("CreateCompatibleDC failed".into()));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let hbitmap = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                OsControlError::Win32(format!("CreateDIBSection failed: {e}"))
            })?;

        if bits.is_null() {
            let _ = DeleteObject(hbitmap.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return Err(OsControlError::Win32("CreateDIBSection returned null".into()));
        }

        let prev = SelectObject(mem_dc, hbitmap.into());
        let ok = BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            origin_x,
            origin_y,
            SRCCOPY,
        )
        .is_ok();

        let byte_len = (width as usize) * (height as usize) * 4;
        let mut rgba = vec![0u8; byte_len];
        if ok {
            let src = core::slice::from_raw_parts(bits as *const u8, byte_len);
            for (dst_px, src_px) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst_px[0] = src_px[2]; // R
                dst_px[1] = src_px[1]; // G
                dst_px[2] = src_px[0]; // B
                dst_px[3] = 255;       // A
            }
        }

        SelectObject(mem_dc, prev);
        let _ = DeleteObject(hbitmap.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if !ok {
            return Err(OsControlError::Win32("BitBlt failed".into()));
        }

        Ok(CapturedScreen {
            origin_x,
            origin_y,
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }
}

/// Encodes `screen` as an uncompressed BMP for fast `capture://` protocol rendering.
pub fn encode_bmp_bytes(screen: &CapturedScreen) -> Result<Vec<u8>, OsControlError> {
    let img = RgbaImage::from_raw(screen.width, screen.height, screen.rgba.clone())
        .ok_or_else(|| OsControlError::Win32("invalid RGBA buffer".into()))?;
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp)
        .map_err(|e| OsControlError::Win32(e.to_string()))?;
    Ok(out)
}

/// Crops `(x, y, w, h)` from `screen`, downscales so `max(w, h) <= max_side`, and encodes JPEG.
pub fn crop_and_downscale_jpeg(
    screen: &CapturedScreen,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    max_side: u32,
) -> Result<Vec<u8>, OsControlError> {
    if screen.width == 0 || screen.height == 0 {
        return Err(OsControlError::Win32("empty screen capture".into()));
    }
    let cx = x.min(screen.width.saturating_sub(1));
    let cy = y.min(screen.height.saturating_sub(1));
    let cw = w.max(1).min(screen.width - cx);
    let ch = h.max(1).min(screen.height - cy);

    let img = RgbaImage::from_raw(screen.width, screen.height, screen.rgba.clone())
        .ok_or_else(|| OsControlError::Win32("invalid RGBA buffer".into()))?;
    let mut cropped = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();

    let longest = cw.max(ch);
    if max_side > 0 && longest > max_side {
        let scale = max_side as f64 / longest as f64;
        let nw = ((cw as f64) * scale).round().max(1.0) as u32;
        let nh = ((ch as f64) * scale).round().max(1.0) as u32;
        cropped = image::imageops::resize(&cropped, nw, nh, FilterType::Triangle);
    }

    let rgb = image::DynamicImage::ImageRgba8(cropped).to_rgb8();
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    encoder
        .encode_image(&rgb)
        .map_err(|e| OsControlError::Win32(e.to_string()))?;
    Ok(out)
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

/// Raw RGBA screenshot of the entire Windows virtual desktop.
#[derive(Debug, Clone)]
pub struct CapturedScreen {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Captures the full virtual screen across all monitors via Win32 GDI `BitBlt`.
pub fn capture_virtual_screen() -> Result<CapturedScreen, OsControlError> {
    // SAFETY: Win32 GDI handles and `CreateDIBSection` buffer are checked for null/failure and released before return.
    unsafe {
        let origin_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let origin_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if width <= 0 || height <= 0 {
            return Err(OsControlError::Win32("invalid virtual screen size".into()));
        }

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err(OsControlError::Win32("GetDC(None) failed".into()));
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return Err(OsControlError::Win32("CreateCompatibleDC failed".into()));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let hbitmap = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                OsControlError::Win32(format!("CreateDIBSection failed: {e}"))
            })?;

        if bits.is_null() {
            let _ = DeleteObject(hbitmap.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return Err(OsControlError::Win32("CreateDIBSection returned null".into()));
        }

        let prev = SelectObject(mem_dc, hbitmap.into());
        let ok = BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            origin_x,
            origin_y,
            SRCCOPY,
        )
        .is_ok();

        let byte_len = (width as usize) * (height as usize) * 4;
        let mut rgba = vec![0u8; byte_len];
        if ok {
            let src = core::slice::from_raw_parts(bits as *const u8, byte_len);
            for (dst_px, src_px) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst_px[0] = src_px[2]; // R
                dst_px[1] = src_px[1]; // G
                dst_px[2] = src_px[0]; // B
                dst_px[3] = 255;       // A
            }
        }

        SelectObject(mem_dc, prev);
        let _ = DeleteObject(hbitmap.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if !ok {
            return Err(OsControlError::Win32("BitBlt failed".into()));
        }

        Ok(CapturedScreen {
            origin_x,
            origin_y,
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }
}

/// Encodes `screen` as an uncompressed BMP for fast `capture://` protocol rendering.
pub fn encode_bmp_bytes(screen: &CapturedScreen) -> Result<Vec<u8>, OsControlError> {
    let img = RgbaImage::from_raw(screen.width, screen.height, screen.rgba.clone())
        .ok_or_else(|| OsControlError::Win32("invalid RGBA buffer".into()))?;
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp)
        .map_err(|e| OsControlError::Win32(e.to_string()))?;
    Ok(out)
}

/// Crops `(x, y, w, h)` from `screen`, downscales so `max(w, h) <= max_side`, and encodes JPEG.
pub fn crop_and_downscale_jpeg(
    screen: &CapturedScreen,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    max_side: u32,
) -> Result<Vec<u8>, OsControlError> {
    if screen.width == 0 || screen.height == 0 {
        return Err(OsControlError::Win32("empty screen capture".into()));
    }
    let cx = x.min(screen.width.saturating_sub(1));
    let cy = y.min(screen.height.saturating_sub(1));
    let cw = w.max(1).min(screen.width - cx);
    let ch = h.max(1).min(screen.height - cy);

    let img = RgbaImage::from_raw(screen.width, screen.height, screen.rgba.clone())
        .ok_or_else(|| OsControlError::Win32("invalid RGBA buffer".into()))?;
    let mut cropped = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();

    let longest = cw.max(ch);
    if max_side > 0 && longest > max_side {
        let scale = max_side as f64 / longest as f64;
        let nw = ((cw as f64) * scale).round().max(1.0) as u32;
        let nh = ((ch as f64) * scale).round().max(1.0) as u32;
        cropped = image::imageops::resize(&cropped, nw, nh, FilterType::Triangle);
    }

    let rgb = image::DynamicImage::ImageRgba8(cropped).to_rgb8();
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    encoder
        .encode_image(&rgb)
        .map_err(|e| OsControlError::Win32(e.to_string()))?;
    Ok(out)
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

    #[test]
    fn crop_downscales_and_produces_valid_jpeg_and_bmp() {
        let screen = CapturedScreen {
            origin_x: 0,
            origin_y: 0,
            width: 2000,
            height: 1000,
            rgba: vec![128u8; 2000 * 1000 * 4],
        };
        let bmp = encode_bmp_bytes(&screen).expect("bmp encodes");
        assert_eq!(&bmp[..2], b"BM");

        let jpg = crop_and_downscale_jpeg(&screen, 100, 100, 1800, 900, 1280).expect("jpeg encodes");
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
    }
}
