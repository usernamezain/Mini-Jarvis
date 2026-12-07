//! Windows OS integration: monitor/DPI geometry, screen capture, typing injection, and app control.

pub mod app_control;

use image::imageops::FilterType;
use image::{ImageFormat, RgbaImage};
use mini_jarvis_core::DockEdge;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationValuePattern, UIA_ButtonControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_TabControlTypeId,
    UIA_TabItemControlTypeId, UIA_TextPatternId, UIA_TitleBarControlTypeId,
    UIA_ToolBarControlTypeId, UIA_TreeControlTypeId, UIA_TreeItemControlTypeId,
    UIA_ValuePatternId,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
    SetWindowLongPtrW, GUITHREADINFO, GWL_EXSTYLE, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Errors from Win32 / UIA OS control operations.
#[derive(Debug, Error)]
pub enum OsControlError {
    #[error("win32 operation failed: {0}")]
    Win32(String),
    #[error("target window is elevated; typing into admin windows is blocked")]
    ElevatedTarget,
    #[error("focused element is a password field; typing is blocked")]
    PasswordField,
    #[error("cannot type into Mini Jarvis itself; focus another app first")]
    SelfTarget,
    #[error("no external target window is focused")]
    NoTarget,
    #[error("protected system or security app cannot be closed: {0}")]
    ProtectedTarget(String),
    #[error("typing cancelled")]
    Cancelled,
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

/// Computed OS window + CSS tail placement for an anchored board-v2 popup (`P2-A1`, `P2-A3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PopupPlacement {
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub popup_w: i32,
    pub popup_h: i32,
    pub shadow_pad: i32,
    pub flipped_up: bool,
    pub tail_x: i32,
    pub dpi: u32,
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

/// Queries the work area and effective DPI for the monitor containing `rect`.
pub fn work_area_for_rect(rect: &PhysicalRect) -> MonitorWorkArea {
    // SAFETY: `MonitorFromRect` and `GetMonitorInfoW` operate on stack-initialized structs.
    unsafe {
        let rc = RECT {
            left: rect.x,
            top: rect.y,
            right: rect.x + rect.width.max(1),
            bottom: rect.y + rect.height.max(1),
        };
        let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTOPRIMARY);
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
            primary_work_area()
        }
    }
}

/// Captures the active text caret rect in physical screen coordinates (`GetGUIThreadInfo` + `ClientToScreen`),
/// falling back to cursor position or focused window center (`P2-A1`).
pub fn capture_caret_anchor_rect(hwnd: isize) -> PhysicalRect {
    // SAFETY: Win32 thread/window/caret queries operate on stack-initialized structs and handle checks.
    unsafe {
        let target = HWND(hwnd as *mut core::ffi::c_void);
        if hwnd != 0 && IsWindow(Some(target)).as_bool() {
            let tid = GetWindowThreadProcessId(target, None);
            if tid != 0 {
                let mut gti = GUITHREADINFO {
                    cbSize: core::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if GetGUIThreadInfo(tid, &mut gti).is_ok() {
                    let caret_hwnd = if !gti.hwndCaret.is_invalid() {
                        gti.hwndCaret
                    } else {
                        target
                    };
                    let cw = gti.rcCaret.right - gti.rcCaret.left;
                    let ch = gti.rcCaret.bottom - gti.rcCaret.top;
                    if cw >= 0 && ch > 0 {
                        let mut pt = POINT {
                            x: gti.rcCaret.left,
                            y: gti.rcCaret.top,
                        };
                        if ClientToScreen(caret_hwnd, &mut pt).as_bool() {
                            return PhysicalRect {
                                x: pt.x,
                                y: pt.y,
                                width: cw.max(2),
                                height: ch.max(18),
                            };
                        }
                    }
                }
            }
            let mut wrc = RECT::default();
            if GetWindowRect(target, &mut wrc).is_ok() {
                let mut cur = POINT::default();
                if GetCursorPos(&mut cur).is_ok()
                    && cur.x >= wrc.left
                    && cur.x <= wrc.right
                    && cur.y >= wrc.top
                    && cur.y <= wrc.bottom
                {
                    return PhysicalRect {
                        x: cur.x,
                        y: cur.y,
                        width: 4,
                        height: 18,
                    };
                }
                return PhysicalRect {
                    x: wrc.left + (wrc.right - wrc.left) / 2,
                    y: wrc.top + (wrc.bottom - wrc.top) / 3,
                    width: 4,
                    height: 18,
                };
            }
        }
        let mut cur = POINT::default();
        if GetCursorPos(&mut cur).is_ok() {
            return PhysicalRect {
                x: cur.x,
                y: cur.y,
                width: 4,
                height: 18,
            };
        }
        let work = primary_work_area();
        PhysicalRect {
            x: work.left + work.width() / 2,
            y: work.top + work.height() / 3,
            width: 4,
            height: 18,
        }
    }
}

/// Sends `Ctrl+Z` to `hwnd` to undo the last dictation batch (`P2-A4`).
pub fn send_ctrl_z_to_window(hwnd: Option<isize>) -> Result<(), OsControlError> {
    if let Some(h) = hwnd {
        // SAFETY: `IsWindow` and `SetForegroundWindow` guard valid target HWND.
        unsafe {
            let w = HWND(h as *mut core::ffi::c_void);
            if IsWindow(Some(w)).as_bool() {
                let _ = SetForegroundWindow(w);
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }
    }
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY('Z' as u16),
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY('Z' as u16),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    // SAFETY: `inputs` is a valid contiguous array of `INPUT` structs.
    let sent = unsafe { SendInput(&inputs, core::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        return Err(OsControlError::Win32("SendInput Ctrl+Z failed".into()));
    }
    Ok(())
}

/// Board Frame 1 placement algorithm (`P2-A1`, `P2-A3`):
/// - Below anchor with `12px` gap; flips above if `popup_h + 16` doesn't fit below and room above.
/// - `x` centered on anchor and clamped `10px` from monitor work-area edges.
/// - `tail_x` tracks anchor center, clamped `[18, popup_w - 18]`.
/// - OS window expands by `shadow_pad` on every side so drop-shadow and tail are never clipped.
pub fn place_popup_in_work_area(
    work: &MonitorWorkArea,
    anchor: PhysicalRect,
    popup_w: i32,
    popup_h: i32,
    shadow_pad: i32,
) -> PopupPlacement {
    let scale = work.dpi.max(96) as f64 / 96.0;
    let work_log_w = ((work.width() as f64) / scale).round() as i32;
    let work_log_h = ((work.height() as f64) / scale).round() as i32;

    let pw = popup_w.min((work_log_w - 20).max(160)).max(120);
    let ph = popup_h.min((work_log_h - 24).max(100)).max(80);
    let pad = shadow_pad.max(0);

    let ax = ((anchor.x - work.left) as f64 / scale).round() as i32;
    let ay = ((anchor.y - work.top) as f64 / scale).round() as i32;
    let aw = (anchor.width.max(2) as f64 / scale).round() as i32;
    let ah = (anchor.height.max(12) as f64 / scale).round() as i32;
    let acx = ax + aw / 2;

    let flipped_up = (ay + ah + ph + 16 > work_log_h) && (ay > ph + 16);
    let max_x = (work_log_w - pw - 10).max(10);
    let px = (acx - pw / 2).clamp(10, max_x);
    let py = if flipped_up {
        (ay - ph - 12).max(10)
    } else {
        (ay + ah + 12).min((work_log_h - ph - 10).max(10))
    };

    let tail_x = (acx - px).clamp(18, (pw - 18).max(18));

    let win_x = work.left + ((px - pad) as f64 * scale).round() as i32;
    let win_y = work.top + ((py - pad) as f64 * scale).round() as i32;
    let win_w = ((pw + pad * 2) as f64 * scale).round() as i32;
    let win_h = ((ph + pad * 2) as f64 * scale).round() as i32;

    PopupPlacement {
        win_x,
        win_y,
        win_w,
        win_h,
        popup_w: pw,
        popup_h: ph,
        shadow_pad: pad,
        flipped_up,
        tail_x,
        dpi: work.dpi.max(96),
    }
}

/// Computes physical window bounds for a popup anchored near `anchor` (e.g. capture selection), clamped inside `work` (`P1-A1`).
pub fn anchored_popup_bounds(
    work: &MonitorWorkArea,
    anchor: &PhysicalRect,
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
    let gap = (10.0 * scale).round() as i32;

    let ideal_x = anchor.x + (anchor.width - width) / 2;
    let x = ideal_x.clamp(work.left, (work.right - width).max(work.left));

    let below_y = anchor.y + anchor.height + gap;
    let above_y = anchor.y - height - gap;
    let y = if below_y + height <= work.bottom {
        below_y
    } else if above_y >= work.top {
        above_y
    } else {
        (anchor.y + (anchor.height - height) / 2).clamp(work.top, (work.bottom - height).max(work.top))
    };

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
            for (dst_px, src_px) in rgba
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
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

/// Computes physical window bounds for the `toast` window inside `work`.
pub fn toast_window_bounds(
    work: &MonitorWorkArea,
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
    let margin = (20.0 * scale).round() as i32;
    let x = (work.left + (work.width() - width) / 2)
        .clamp(work.left, (work.right - width).max(work.left));
    let y = (work.bottom - height - margin).max(work.top);
    PhysicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Computes physical window bounds for a centered window (e.g., Settings or Notes) clamped to `work`.
pub fn centered_window_bounds(
    work: &MonitorWorkArea,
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
    let x = (work.left + (work.width() - width) / 2)
        .clamp(work.left, (work.right - width).max(work.left));
    let y = (work.top + (work.height() - height) / 2)
        .clamp(work.top, (work.bottom - height).max(work.top));
    PhysicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Classification of the currently focused UI Automation element at trigger time (`R1-A5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusKind {
    Editable,
    Password,
    NonEditable,
    Uncertain,
}

/// Target window + focus metadata captured before any Mini Jarvis window appears (`R1-A3`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapturedTarget {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub focus_kind: FocusKind,
}

/// Applies `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` to an HWND so clicking it never steals foreground focus (`R1-A3`).
pub fn apply_no_activate(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    // SAFETY: `hwnd` is a valid top-level window handle provided by Tauri; we OR in `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`.
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        if IsWindow(Some(h)).as_bool() {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let target = ex | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize);
            if target != ex {
                let _ = SetWindowLongPtrW(h, GWL_EXSTYLE, target);
            }
        }
    }
}

/// Clears or sets `WS_EX_NOACTIVATE` so a reused window can accept clicks and keyboard focus when needed.
pub fn set_window_activatable(hwnd: isize, activatable: bool) {
    if hwnd == 0 {
        return;
    }
    // SAFETY: `hwnd` is a valid top-level window handle; we toggle `WS_EX_NOACTIVATE`.
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        if IsWindow(Some(h)).as_bool() {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let target = if activatable {
                ex & !(WS_EX_NOACTIVATE.0 as isize)
            } else {
                ex | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize)
            };
            if target != ex {
                let _ = SetWindowLongPtrW(h, GWL_EXSTYLE, target);
            }
            if activatable {
                let _ = SetForegroundWindow(h);
            }
        }
    }
}

/// Returns `true` if `hwnd` still refers to an existing Win32 window.
pub fn is_target_still_valid(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    // SAFETY: `IsWindow` checks handle validity without dereferencing user memory.
    unsafe { IsWindow(Some(HWND(hwnd as *mut core::ffi::c_void))).as_bool() }
}

/// Inspects the currently focused UI Automation element to classify whether it accepts text input.
pub fn inspect_focused_element() -> FocusKind {
    // SAFETY: Initializes COM apartment on current worker thread, queries `IUIAutomation::GetFocusedElement`, and cleans up.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let kind = (|| -> windows::core::Result<FocusKind> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let elem = uia.GetFocusedElement()?;
            if elem.CurrentIsPassword()?.as_bool() {
                return Ok(FocusKind::Password);
            }
            if !elem.CurrentIsEnabled()?.as_bool() {
                return Ok(FocusKind::NonEditable);
            }
            let ctrl = elem.CurrentControlType()?;
            if ctrl == UIA_EditControlTypeId || ctrl == UIA_DocumentControlTypeId {
                return Ok(FocusKind::Editable);
            }
            if let Ok(val_pat) = elem.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && let Ok(ro) = val_pat.CurrentIsReadOnly()
            {
                return Ok(if ro.as_bool() {
                    FocusKind::NonEditable
                } else {
                    FocusKind::Editable
                });
            }
            if elem.GetCurrentPattern(UIA_TextPatternId).is_ok()
                && elem.CurrentIsKeyboardFocusable().map(|b| b.as_bool()).unwrap_or(false)
            {
                return Ok(FocusKind::Editable);
            }
            if ctrl == UIA_ButtonControlTypeId
                || ctrl == UIA_MenuItemControlTypeId
                || ctrl == UIA_ListControlTypeId
                || ctrl == UIA_ListItemControlTypeId
                || ctrl == UIA_TreeControlTypeId
                || ctrl == UIA_TreeItemControlTypeId
                || ctrl == UIA_TabControlTypeId
                || ctrl == UIA_TabItemControlTypeId
                || ctrl == UIA_TitleBarControlTypeId
                || ctrl == UIA_ToolBarControlTypeId
            {
                return Ok(FocusKind::NonEditable);
            }
            Ok(FocusKind::NonEditable)
        })()
        .unwrap_or(FocusKind::Uncertain);
        if need_uninit {
            CoUninitialize();
        }
        kind
    }
}

/// Captures the external foreground window and its UIA focus state before showing any UI (`R1-A3`).
pub fn capture_target_before_ui() -> Option<CapturedTarget> {
    // SAFETY: Queries `GetForegroundWindow`, `GetWindowThreadProcessId`, `GetWindowTextW`, and UIA focus.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
        let focus_kind = inspect_focused_element();
        Some(CapturedTarget {
            hwnd: hwnd.0 as isize,
            pid,
            title,
            focus_kind,
        })
    }
}

/// Returns the current foreground HWND (as `isize`) if it belongs to another process.
pub fn current_external_foreground_hwnd() -> Option<(isize, String)> {
    // SAFETY: `GetForegroundWindow`, `GetWindowThreadProcessId`, and `GetWindowTextW` operate on valid HWND/stack buffers.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
        Some((hwnd.0 as isize, title))
    }
}

/// Checks whether `pid` is running elevated (admin). Access-denied is treated as elevated.
pub fn is_process_elevated(pid: u32) -> bool {
    // SAFETY: Win32 process/token handles are checked and closed before returning.
    unsafe {
        let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return true;
        };
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token).is_ok();
        let _ = CloseHandle(proc_handle);
        if !opened {
            return true;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            core::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !ok {
            return true;
        }
        elevation.TokenIsElevated != 0
    }
}

/// Checks via Windows UI Automation whether the currently focused element is a password field.
pub fn is_focused_element_password() -> bool {
    // SAFETY: Initializes COM apartment on current worker thread, queries `IUIAutomation::GetFocusedElement`, and cleans up.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let is_pw = (|| -> windows::core::Result<bool> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let elem = uia.GetFocusedElement()?;
            let pw = elem.CurrentIsPassword()?;
            Ok(pw.as_bool())
        })()
        .unwrap_or(false);
        if need_uninit {
            CoUninitialize();
        }
        is_pw
    }
}

fn vk_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: if up {
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                } else {
                    KEYEVENTF_UNICODE
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Converts `text` into Win32 `INPUT` structs (`KEYEVENTF_UNICODE`, with UTF-16 surrogate pairs for non-BMP chars).
pub fn build_unicode_inputs(text: &str) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity(text.len() * 2);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                inputs.push(vk_input(VK_RETURN, false));
                inputs.push(vk_input(VK_RETURN, true));
            }
            '\n' => {
                inputs.push(vk_input(VK_RETURN, false));
                inputs.push(vk_input(VK_RETURN, true));
            }
            '\t' => {
                inputs.push(vk_input(VK_TAB, false));
                inputs.push(vk_input(VK_TAB, true));
            }
            other => {
                let mut buf = [0u16; 2];
                for unit in other.encode_utf16(&mut buf).iter().copied() {
                    inputs.push(unicode_input(unit, false));
                    inputs.push(unicode_input(unit, true));
                }
            }
        }
    }
    inputs
}

/// Types `text` into `target_hwnd` (or current foreground if `None`) using `SendInput` with default 18ms batch delay.
pub fn type_into_window<F>(
    target_hwnd: Option<isize>,
    text: &str,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<(), OsControlError>
where
    F: FnMut(usize, usize),
{
    type_into_window_with_delay(target_hwnd, text, 18, cancel, on_progress)
}

/// Types `text` into `target_hwnd` using `SendInput`, respecting `delay_ms` per batch and safety guards.
pub fn type_into_window_with_delay<F>(
    target_hwnd: Option<isize>,
    text: &str,
    delay_ms: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(), OsControlError>
where
    F: FnMut(usize, usize),
{
    let clamped_delay = delay_ms.min(100);
    // SAFETY: All Win32 HWND, process elevation, UIA, and `SendInput` calls are validated before injection.
    unsafe {
        let hwnd = match target_hwnd {
            Some(raw) if raw != 0 => {
                if !is_target_still_valid(raw) {
                    return Err(OsControlError::NoTarget);
                }
                let h = HWND(raw as *mut core::ffi::c_void);
                let fg = GetForegroundWindow();
                if fg != h {
                    let cur_tid = GetCurrentThreadId();
                    let fg_tid = if !fg.0.is_null() {
                        GetWindowThreadProcessId(fg, None)
                    } else {
                        0
                    };
                    let tgt_tid = GetWindowThreadProcessId(h, None);
                    if fg_tid != 0 && fg_tid != cur_tid {
                        let _ = AttachThreadInput(cur_tid, fg_tid, true);
                    }
                    if tgt_tid != 0 && tgt_tid != cur_tid && tgt_tid != fg_tid {
                        let _ = AttachThreadInput(cur_tid, tgt_tid, true);
                    }
                    let _ = SetForegroundWindow(h);
                    if tgt_tid != 0 && tgt_tid != cur_tid && tgt_tid != fg_tid {
                        let _ = AttachThreadInput(cur_tid, tgt_tid, false);
                    }
                    if fg_tid != 0 && fg_tid != cur_tid {
                        let _ = AttachThreadInput(cur_tid, fg_tid, false);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(45));
                }
                h
            }
            _ => GetForegroundWindow(),
        };

        if hwnd.0.is_null() {
            return Err(OsControlError::NoTarget);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return Err(OsControlError::NoTarget);
        }
        if pid == std::process::id() {
            return Err(OsControlError::SelfTarget);
        }
        if is_process_elevated(pid) {
            return Err(OsControlError::ElevatedTarget);
        }
        if is_focused_element_password() {
            return Err(OsControlError::PasswordField);
        }

        let inputs = build_unicode_inputs(text);
        let total_chars = text.chars().count().max(1);
        let total_inputs = inputs.len();
        if total_inputs == 0 {
            return Ok(());
        }

        let mut sent = 0usize;
        for chunk in inputs.chunks(8) {
            if cancel.load(Ordering::Relaxed)
                || (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0
            {
                return Err(OsControlError::Cancelled);
            }
            let n = SendInput(chunk, core::mem::size_of::<INPUT>() as i32);
            if n == 0 {
                return Err(OsControlError::Win32(
                    "SendInput blocked or returned 0".into(),
                ));
            }
            sent += chunk.len();
            let done_chars = ((sent * total_chars) / total_inputs).min(total_chars);
            on_progress(done_chars, total_chars);
            if clamped_delay > 0 {
                std::thread::sleep(std::time::Duration::from_millis(clamped_delay));
            }
        }

        Ok(())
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

    #[test]
    fn anchored_popup_stays_inside_work_area_when_near_edges() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
            dpi: 96,
        };
        let bottom_sel = PhysicalRect {
            x: 1700,
            y: 900,
            width: 180,
            height: 100,
        };
        let p = anchored_popup_bounds(&work, &bottom_sel, 360, 300);
        assert!(p.x >= work.left && p.x + p.width <= work.right);
        assert!(p.y >= work.top && p.y + p.height <= work.bottom);
        assert!(p.y < bottom_sel.y);
    }

    #[test]
    fn centered_window_clamps_at_high_dpi() {
        let work_200 = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            dpi: 192,
        };
        let r = centered_window_bounds(&work_200, 440, 560);
        assert!(r.width <= work_200.width());
        assert!(r.height <= work_200.height());
        assert!(r.x >= work_200.left && r.y >= work_200.top);
    }

    #[test]
    fn unicode_inputs_encode_bmp_and_surrogate_pairs() {
        let inputs = build_unicode_inputs("A\n🚀");
        // 'A' -> 2 INPUTs, '\n' -> 2 INPUTs, '🚀' (U+1F680) -> 2 UTF-16 code units -> 4 INPUTs
        assert_eq!(inputs.len(), 8);
        unsafe {
            assert_eq!(inputs[0].Anonymous.ki.wScan, 'A' as u16);
            assert_eq!(inputs[2].Anonymous.ki.wVk, VK_RETURN);
            assert_eq!(inputs[4].Anonymous.ki.wScan, 0xD83D);
            assert_eq!(inputs[6].Anonymous.ki.wScan, 0xDE80);
        }
    }

    #[test]
    fn board_v2_placement_flips_above_near_bottom_and_tracks_tail() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
            dpi: 96,
        };
        let anchor_bottom = PhysicalRect {
            x: 900,
            y: 920,
            width: 40,
            height: 20,
        };
        let p = place_popup_in_work_area(&work, anchor_bottom, 300, 180, 24);
        assert!(p.flipped_up);
        assert_eq!(p.win_y + 24 + 180 + 12, anchor_bottom.y);
        assert_eq!(p.tail_x, 150);
    }

    #[test]
    fn board_v2_placement_clamps_near_right_edge_and_clamps_tail() {
        let work = MonitorWorkArea {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
            dpi: 144, // 150% DPI
        };
        let anchor_right = PhysicalRect {
            x: 3820,
            y: 200,
            width: 10,
            height: 24,
        };
        let p = place_popup_in_work_area(&work, anchor_right, 320, 220, 24);
        assert!(!p.flipped_up);
        // Right edge of popup (win_x + (pad + popup_w)*1.5) stays <= 3840 - 10*1.5
        let popup_right = p.win_x + ((p.shadow_pad + p.popup_w) as f64 * 1.5).round() as i32;
        assert!(popup_right <= 3840 - 15 + 2);
        assert_eq!(p.tail_x, 320 - 18);
    }
}
