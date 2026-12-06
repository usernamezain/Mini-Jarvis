#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mini_jarvis_core::AppConfig;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::MacosLauncher;

#[tauri::command]
fn health_check() -> String {
    let screen = mini_jarvis_os_control::primary_screen_size();
    let audio_ok = mini_jarvis_audio::pipeline_ready();
    let _cfg = AppConfig::default();
    let _provider = mini_jarvis_ai::LlmProvider::default();
    format!("OK ({}x{}, audio={})", screen.width, screen.height, audio_ok)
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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("mascot") {
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![health_check, toggle_panel])
        .run(tauri::generate_context!())
        .expect("error while running Mini Jarvis");
}
