//! Windows installed-app indexing, exact app resolution, protected deny-list, and graceful WM_CLOSE (`M5-A6`, `M5-A7`).

use crate::OsControlError;
use serde::Serialize;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
};

const PROTECTED_PROCESSES: &[&str] = &[
    "explorer",
    "dwm",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "smss",
    "system",
    "idle",
    "taskmgr",
    "registry",
    "msmpeng",
    "nissrv",
    "securityhealthservice",
    "securityhealthsystray",
    "defender",
    "antivirus",
    "avast",
    "avg",
    "bitdefender",
    "kaspersky",
    "mcafee",
    "norton",
    "eset",
    "sophos",
    "malwarebytes",
    "mini-jarvis",
    "pokey",
];

/// Returns `true` if `name` refers to Windows shell/system, security software, or Pokey itself (`M5-A6`).
pub fn is_protected_process(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    if stem.is_empty() {
        return true;
    }
    PROTECTED_PROCESSES
        .iter()
        .any(|&p| stem == p || stem.contains(p))
}

#[derive(Debug, Clone, Serialize)]
pub struct InstalledApp {
    pub name: String,
    pub target: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunningAppWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OpenAppOutcome {
    FocusedExisting { name: String },
    Launched { name: String, target: String },
    Ambiguous { candidates: Vec<String> },
    NotFound { query: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct ClosedAppOutcome {
    pub process_name: String,
    pub windows_signaled: usize,
}

fn collect_lnk_recursive(dir: &Path, out: &mut Vec<InstalledApp>, depth: usize) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_recursive(&path, out, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let clean = stem.trim().to_string();
            if !clean.is_empty() {
                out.push(InstalledApp {
                    name: clean,
                    target: path.to_string_lossy().into_owned(),
                    source: "start_menu".to_string(),
                });
            }
        }
    }
}

/// Indexes Start Menu shortcuts and built-in Windows utilities (`M5-A7`).
pub fn index_installed_apps() -> Vec<InstalledApp> {
    let mut apps = vec![
        InstalledApp {
            name: "Notepad".into(),
            target: "notepad.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "Calculator".into(),
            target: "calc.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "Paint".into(),
            target: "mspaint.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "Windows Terminal".into(),
            target: "wt.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "Command Prompt".into(),
            target: "cmd.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "PowerShell".into(),
            target: "powershell.exe".into(),
            source: "builtin".into(),
        },
        InstalledApp {
            name: "Snipping Tool".into(),
            target: "snippingtool.exe".into(),
            source: "builtin".into(),
        },
    ];

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let user_start = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        collect_lnk_recursive(&user_start, &mut apps, 0);
    }
    if let Some(progdata) = std::env::var_os("ProgramData") {
        let common_start = PathBuf::from(progdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        collect_lnk_recursive(&common_start, &mut apps, 0);
    }
    apps
}

/// Scores and returns matching installed apps ordered best-first (`M5-A7`).
pub fn resolve_app_matches(query: &str, apps: &[InstalledApp]) -> Vec<InstalledApp> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, &InstalledApp)> = Vec::new();
    for app in apps {
        let name = app.name.to_ascii_lowercase();
        let score = if name == q {
            0
        } else if name.starts_with(&q) {
            1
        } else if name.split_whitespace().any(|w| w == q) {
            2
        } else if name.contains(&q) {
            3
        } else {
            continue;
        };
        scored.push((score, app));
    }
    scored.sort_by_key(|(s, a)| (*s, a.name.len()));
    if let Some((best, _)) = scored.first()
        && *best == 0
    {
        return scored
            .into_iter()
            .filter(|(s, _)| *s == 0)
            .map(|(_, a)| a.clone())
            .take(1)
            .collect();
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (_, a) in scored {
        if seen.insert(a.name.to_ascii_lowercase()) {
            out.push(a.clone());
        }
        if out.len() >= 5 {
            break;
        }
    }
    out
}

fn process_name_for_pid(pid: u32) -> String {
    // SAFETY: Queries process image path with limited rights and closes the handle.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    }
}

/// Enumerates visible external top-level windows with titles and process names.
pub fn list_running_app_windows() -> Vec<RunningAppWindow> {
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<RunningAppWindow>) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == std::process::id() {
                return true.into();
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len <= 0 {
                return true.into();
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            let process_name = process_name_for_pid(pid);
            if !process_name.is_empty() {
                out.push(RunningAppWindow {
                    hwnd: hwnd.0 as isize,
                    pid,
                    process_name,
                    title,
                });
            }
        }
        true.into()
    }

    let mut list: Vec<RunningAppWindow> = Vec::new();
    // SAFETY: `list` lives on stack for the duration of synchronous `EnumWindows`.
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM((&raw mut list) as isize));
    }
    list
}

fn focus_hwnd(hwnd: isize) {
    // SAFETY: Validated HWND from `EnumWindows`.
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = SetForegroundWindow(h);
    }
}

fn shell_execute_open(target: &str) -> Result<(), OsControlError> {
    let mut wide: Vec<u16> = target.encode_utf16().collect();
    wide.push(0);
    let mut verb: Vec<u16> = "open".encode_utf16().collect();
    verb.push(0);
    // SAFETY: Null-terminated UTF-16 strings passed to `ShellExecuteW`.
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(OsControlError::Win32(format!(
            "ShellExecuteW failed for '{target}' (code {})",
            res.0 as isize
        )));
    }
    Ok(())
}

/// Opens `query` by focusing an already-running window or launching from the installed-app index (`M5-A7`).
pub fn open_app_by_name(query: &str) -> Result<OpenAppOutcome, OsControlError> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Ok(OpenAppOutcome::NotFound {
            query: query.to_string(),
        });
    }

    // Focus existing running instance first (`M5-A1`).
    let running = list_running_app_windows();
    if let Some(win) = running.iter().find(|w| {
        let stem = w
            .process_name
            .to_ascii_lowercase()
            .strip_suffix(".exe")
            .unwrap_or(&w.process_name.to_ascii_lowercase())
            .to_string();
        stem == q || w.title.to_ascii_lowercase().contains(&q)
    }) {
        focus_hwnd(win.hwnd);
        return Ok(OpenAppOutcome::FocusedExisting {
            name: win.process_name.clone(),
        });
    }

    let index = index_installed_apps();
    let matches = resolve_app_matches(&q, &index);
    match matches.len() {
        0 => Ok(OpenAppOutcome::NotFound {
            query: query.to_string(),
        }),
        1 => {
            let app = &matches[0];
            shell_execute_open(&app.target)?;
            Ok(OpenAppOutcome::Launched {
                name: app.name.clone(),
                target: app.target.clone(),
            })
        }
        _ => {
            // If the first match starts with query and others don't, prefer it; else report ambiguous.
            let first_prefix = matches[0].name.to_ascii_lowercase().starts_with(&q);
            let second_prefix = matches[1].name.to_ascii_lowercase().starts_with(&q);
            if first_prefix && !second_prefix {
                let app = &matches[0];
                shell_execute_open(&app.target)?;
                Ok(OpenAppOutcome::Launched {
                    name: app.name.clone(),
                    target: app.target.clone(),
                })
            } else {
                Ok(OpenAppOutcome::Ambiguous {
                    candidates: matches.into_iter().map(|m| m.name).collect(),
                })
            }
        }
    }
}

/// Resolves the exact running process name matching `query`, refusing protected processes (`M5-A6`).
pub fn resolve_close_target(query: &str) -> Result<Vec<RunningAppWindow>, OsControlError> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Err(OsControlError::NoTarget);
    }
    if is_protected_process(&q) {
        return Err(OsControlError::ProtectedTarget(query.trim().to_string()));
    }
    let running = list_running_app_windows();
    let matches: Vec<RunningAppWindow> = running
        .into_iter()
        .filter(|w| {
            let proc_lower = w.process_name.to_ascii_lowercase();
            let stem = proc_lower.strip_suffix(".exe").unwrap_or(&proc_lower);
            stem == q || proc_lower == q || w.title.to_ascii_lowercase().contains(&q)
        })
        .collect();
    if matches.is_empty() {
        return Err(OsControlError::NoTarget);
    }
    if let Some(prot) = matches.iter().find(|w| is_protected_process(&w.process_name)) {
        return Err(OsControlError::ProtectedTarget(prot.process_name.clone()));
    }
    Ok(matches)
}

/// Sends graceful `WM_CLOSE` only to windows of the exact matched app (`M5-A6`).
pub fn close_app_graceful(query: &str) -> Result<ClosedAppOutcome, OsControlError> {
    let matches = resolve_close_target(query)?;
    let target_proc = matches[0].process_name.clone();
    let mut signaled = 0usize;
    for win in matches {
        if win.process_name.eq_ignore_ascii_case(&target_proc) {
            // SAFETY: Posts `WM_CLOSE` asynchronously to external window.
            unsafe {
                if PostMessageW(
                    Some(HWND(win.hwnd as *mut core::ffi::c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                )
                .is_ok()
                {
                    signaled += 1;
                }
            }
        }
    }
    Ok(ClosedAppOutcome {
        process_name: target_proc,
        windows_signaled: signaled,
    })
}

/// Focuses the first visible external window matching `query` by title or process name.
pub fn focus_window_by_query(query: &str) -> Option<RunningAppWindow> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    let windows = list_running_app_windows();
    let matched = windows
        .into_iter()
        .find(|w| {
            w.title.to_ascii_lowercase().contains(&q)
                || w.process_name.to_ascii_lowercase().contains(&q)
        })?;
    focus_hwnd(matched.hwnd);
    Some(matched)
}

/// Resolves a folder alias or path and opens it in Windows Explorer.
pub fn open_folder_target(target: &str) -> Result<String, OsControlError> {
    let raw = target.trim();
    let lower = raw.to_ascii_lowercase();
    let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".into());
    let resolved: std::path::PathBuf = match lower.as_str() {
        "desktop" => Path::new(&user_profile).join("Desktop"),
        "downloads" | "download" => Path::new(&user_profile).join("Downloads"),
        "documents" | "docs" => Path::new(&user_profile).join("Documents"),
        "pictures" | "photos" => Path::new(&user_profile).join("Pictures"),
        "videos" => Path::new(&user_profile).join("Videos"),
        "music" => Path::new(&user_profile).join("Music"),
        "home" | "user" | "userprofile" => PathBuf::from(&user_profile),
        "temp" | "tmp" => std::env::temp_dir(),
        "appdata" | "roaming" => std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| Path::new(&user_profile).join("AppData\\Roaming")),
        "localappdata" | "local appdata" => std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| Path::new(&user_profile).join("AppData\\Local")),
        "mini jarvis" | "minijarvis" => std::env::var("APPDATA")
            .map(|a| Path::new(&a).join("MiniJarvis"))
            .unwrap_or_else(|_| Path::new(&user_profile).join("AppData\\Roaming\\MiniJarvis")),
        "models" => std::env::var("APPDATA")
            .map(|a| Path::new(&a).join("MiniJarvis\\models"))
            .unwrap_or_else(|_| Path::new(&user_profile).join("AppData\\Roaming\\MiniJarvis\\models")),
        _ => {
            let expanded = raw
                .replace("%TEMP%", &std::env::temp_dir().to_string_lossy())
                .replace("%APPDATA%", &std::env::var("APPDATA").unwrap_or_default())
                .replace("%LOCALAPPDATA%", &std::env::var("LOCALAPPDATA").unwrap_or_default())
                .replace("%USERPROFILE%", &user_profile);
            PathBuf::from(expanded)
        }
    };
    if !resolved.exists() {
        return Err(OsControlError::Win32(format!(
            "Folder not found: {}",
            resolved.display()
        )));
    }
    let path_str = resolved.to_string_lossy().to_string();
    shell_execute_open(&path_str)?;
    Ok(path_str)
}

/// Fast breadth-first file/folder search across a folder or common user directories (1.5s budget).
pub fn fast_find_files(query: &str, folder: Option<&str>) -> Vec<String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".into());
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(f) = folder
        && !f.trim().is_empty()
    {
        let fl = f.trim().to_ascii_lowercase();
        let r = match fl.as_str() {
            "desktop" => Path::new(&user_profile).join("Desktop"),
            "downloads" => Path::new(&user_profile).join("Downloads"),
            "documents" => Path::new(&user_profile).join("Documents"),
            "appdata" => PathBuf::from(std::env::var("APPDATA").unwrap_or_default()),
            "temp" => std::env::temp_dir(),
            _ => PathBuf::from(f.trim()),
        };
        if r.exists() {
            roots.push(r);
        }
    }
    if roots.is_empty() {
        for sub in ["Desktop", "Downloads", "Documents"] {
            let p = Path::new(&user_profile).join(sub);
            if p.exists() {
                roots.push(p);
            }
        }
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let mut queue: std::collections::VecDeque<PathBuf> = roots.into_iter().collect();
    let mut visited = 0usize;
    let mut hits = Vec::new();
    while let Some(dir) = queue.pop_front() {
        if visited >= 4000 || hits.len() >= 15 || std::time::Instant::now() >= deadline {
            break;
        }
        visited += 1;
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains(&q) {
                hits.push(p.to_string_lossy().to_string());
                if hits.len() >= 15 {
                    break;
                }
            }
            if p.is_dir() && !name.starts_with('.') && name != "node_modules" && name != "target" {
                queue.push_back(p);
            }
        }
    }
    hits
}

/// Returns seconds elapsed since the last mouse or keyboard input on Windows.
pub fn user_idle_secs() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    // SAFETY: Stack-initialized `LASTINPUTINFO` with `cbSize` set.
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: core::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if !GetLastInputInfo(&mut lii).as_bool() {
            return 0;
        }
        let now = GetTickCount();
        let diff_ms = now.wrapping_sub(lii.dwTime);
        (diff_ms / 1000) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_deny_list_blocks_system_security_and_pokey() {
        assert!(is_protected_process("explorer.exe"));
        assert!(is_protected_process("MsMpEng.exe"));
        assert!(is_protected_process("mini-jarvis"));
        assert!(is_protected_process("Pokey"));
        assert!(!is_protected_process("notepad.exe"));
        assert!(!is_protected_process("chrome"));
    }

    #[test]
    fn resolves_exact_prefix_and_substring_apps() {
        let apps = vec![
            InstalledApp {
                name: "Notepad".into(),
                target: "notepad.exe".into(),
                source: "builtin".into(),
            },
            InstalledApp {
                name: "Notepad++".into(),
                target: "notepad++.exe".into(),
                source: "start_menu".into(),
            },
        ];
        let m = resolve_app_matches("notepad", &apps);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].name, "Notepad");
    }
}
