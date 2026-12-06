#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mini_jarvis_core::{config_path, load_config_from, save_config_to, AppConfig, DockEdge};
use mini_jarvis_os_control::{mascot_window_bounds, primary_work_area};
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const MASCOT_LOGICAL_W: i32 = 280;
const MASCOT_LOGICAL_H: i32 = 140;

struct AppState {
    config: Mutex<AppConfig>,
}

fn position_mascot(app: &tauri::AppHandle, cfg: &AppConfig) {
    let Some(win) = app.get_webview_window("mascot") else {
        return;
    };
    let work = primary_work_area();
    let rect = mascot_window_bounds(
        &work,
        cfg.dock_edge,
        cfg.vertical_ratio,
        MASCOT_LOGICAL_W,
        MASCOT_LOGICAL_H,
    );
    let _ = win.set_size(PhysicalSize::new(rect.width as u32, rect.height as u32));
    let _ = win.set_position(PhysicalPosition::new(rect.x, rect.y));
}

fn toggle_mascot_overlay(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("mascot") {
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit("mascot:toggle", ());
    }
}

#[tauri::command]
fn health_check() -> String {
    let screen = mini_jarvis_os_control::primary_screen_size();
    let audio_ok = mini_jarvis_audio::pipeline_ready();
    let _provider = mini_jarvis_ai::LlmProvider::default();
    format!("OK ({}x{}, audio={})", screen.width, screen.height, audio_ok)
}

#[tauri::command]
fn mascot_ready(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> DockEdge {
    let cfg = state
        .config
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    position_mascot(&app, &cfg);
    if let Some(win) = app.get_webview_window("mascot") {
        let _ = win.show();
    }
    cfg.dock_edge
}

#[tauri::command]
fn set_dock_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    edge: DockEdge,
    vertical_ratio: Option<f64>,
) -> Result<(), String> {
    let updated = {
        let mut guard = state.config.lock().map_err(|_| "config lock poisoned")?;
        guard.dock_edge = edge;
        if let Some(r) = vertical_ratio {
            guard.vertical_ratio = r;
        }
        *guard = guard.clone().sanitized();
        guard.clone()
    };
    save_config_to(&config_path(), &updated).map_err(|e| e.to_string())?;
    position_mascot(&app, &updated);
    let _ = app.emit_to("mascot", "mascot:dock-edge", updated.dock_edge);
    Ok(())
}

#[tauri::command]
fn toggle_panel(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(panel) = app.get_webview_window("panel") {
        panel.close().map_err(|e| e.to_string())?;
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "panel", WebviewUrl::App("panel.html".into()))
        .title("Mini Jarvis")
        .inner_size(380.0, 480.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn setup_tray(app: &tauri::App, initial_muted: bool) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Mini Jarvis", true, None::<&str>)?;
    let capture = MenuItem::with_id(app, "capture", "Capture region (M3)", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Mute voice", true, initial_muted, None::<&str>)?;
    let dock_left = MenuItem::with_id(app, "dock_left", "Dock on left edge", true, None::<&str>)?;
    let dock_right = MenuItem::with_id(app, "dock_right", "Dock on right edge", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings (M2)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open,
            &capture,
            &mute,
            &PredefinedMenuItem::separator(app)?,
            &dock_left,
            &dock_right,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mute_item = mute.clone();
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Mini Jarvis")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => toggle_mascot_overlay(app),
            "mute" => {
                let state = app.state::<AppState>();
                if let Ok(mut guard) = state.config.lock() {
                    guard.muted = !guard.muted;
                    let _ = mute_item.set_checked(guard.muted);
                    let _ = save_config_to(&config_path(), &guard);
                }
            }
            "dock_left" | "dock_right" => {
                let edge = if event.id.as_ref() == "dock_left" {
                    DockEdge::Left
                } else {
                    DockEdge::Right
                };
                let state = app.state::<AppState>();
                if let Ok(mut guard) = state.config.lock() {
                    guard.dock_edge = edge;
                    let _ = save_config_to(&config_path(), &guard);
                    position_mascot(app, &guard);
                    let _ = app.emit_to("mascot", "mascot:dock-edge", edge);
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_mascot_overlay(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

fn main() {
    let initial_cfg = load_config_from(&config_path()).unwrap_or_default();
    let initial_hotkey = initial_cfg.toggle_hotkey.clone();
    let initial_muted = initial_cfg.muted;

    tauri::Builder::default()
        .manage(AppState {
            config: Mutex::new(initial_cfg),
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            toggle_mascot_overlay(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_mascot_overlay(app);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            if window.label() == "mascot"
                && matches!(event, WindowEvent::Focused(false))
            {
                let _ = window.emit("mascot:dock", ());
            }
        })
        .setup(move |app| {
            setup_tray(app, initial_muted)?;
            let _ = app.global_shortcut().register(initial_hotkey.as_str());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            health_check,
            mascot_ready,
            set_dock_config,
            toggle_panel
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mini Jarvis");
}
