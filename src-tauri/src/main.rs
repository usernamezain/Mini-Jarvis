#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mini_jarvis_ai::local_models::{
    delete_model_pack, download_file_if_missing, download_file_with_progress, ensure_kws_models,
    ensure_kws_models_with_progress, ensure_onnxruntime_dll,
    ensure_onnxruntime_dll_with_progress, ensure_parakeet_models_with_progress, ensure_streaming_stt_models, fetch_github_release_asset,
    kokoro_model_path, kokoro_voice_path, list_model_packs, parakeet_is_installed,
    split_sentences_for_tts, streaming_stt_dir, whisper_model_path,
    KokoroTtsEngine, ModelPackStatus, ParakeetOfflineEngine, StreamingCommitter,
    StreamingSttEngine, WakeWordEngine, WhisperSttEngine, KOKORO_MODEL_URL, KOKORO_VOICE_BASE_URL,
    ONNXRUNTIME_DLL_FILE, STREAMING_DECODER_FILE, STREAMING_ENCODER_FILE, STREAMING_JOINER_FILE,
    STREAMING_STT_BASE_URL, STREAMING_TOKENS_FILE, WHISPER_BASE_EN_URL,
};
use mini_jarvis_ai::{
    run_do_command as ai_run_do_command, stream_chat, stream_vision, AgentToolCall, AiErrorKind,
    ChatRole, ChatTurn, LlmProvider, ReqwestTransport, VisionAction,
};
use mini_jarvis_audio::{play_pcm_24k_mono, trim_silence_vad, MicRecorder};
use mini_jarvis_core::{
    app_data_dir, config_path, get_api_key, has_api_key, load_config_from, models_dir,
    save_config_to, set_api_key, shortcut_conflicts, AppConfig, DockEdge,
};
use mini_jarvis_os_control::app_control::{
    close_app_graceful, fast_find_files, focus_window_by_query, index_installed_apps,
    list_running_app_windows, open_app_by_name, open_folder_target, resolve_close_target,
    user_idle_secs, InstalledApp, OpenAppOutcome,
};
use mini_jarvis_os_control::{
    apply_no_activate, capture_caret_anchor_rect, capture_target_before_ui,
    capture_virtual_screen, centered_window_bounds, crop_and_downscale_jpeg, encode_bmp_bytes,
    is_target_still_valid, mascot_window_bounds, panel_window_bounds, place_popup_in_work_area,
    primary_work_area, send_ctrl_z_to_window, set_window_activatable, toast_window_bounds,
    type_into_window_with_delay, work_area_for_rect, CapturedScreen, CapturedTarget, FocusKind,
    PhysicalRect,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::http::Response;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::{oneshot, watch};

const POPUP_SHADOW_PAD: i32 = 24;
const MASCOT_LOGICAL_W: i32 = 280;
const MASCOT_LOGICAL_H: i32 = 140;
const MENU_LOGICAL_W: i32 = 270;
const MENU_LOGICAL_H: i32 = 268;
const LISTENING_LOGICAL_W: i32 = 300;
const LISTENING_LOGICAL_H: i32 = 148;
const PANEL_LOGICAL_W: i32 = 360;
const PANEL_LOGICAL_H: i32 = 310;

#[derive(Debug, Clone, Serialize)]
struct ChatMessage {
    id: u64,
    role: ChatRole,
    text: String,
    error: Option<AiErrorKind>,
    error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ResultCardSnapshot {
    action: String,
    text: String,
    streaming: bool,
    error: Option<AiErrorKind>,
    error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct PanelSnapshot {
    provider: LlmProvider,
    messages: Vec<ChatMessage>,
    streaming: bool,
    gemini_configured: bool,
    groq_configured: bool,
    dock_edge: DockEdge,
    muted: bool,
    result: Option<ResultCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
struct OverlayBounds {
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, Serialize)]
struct ResultStartPayload {
    action: String,
}

#[derive(Debug, Clone, Serialize)]
struct ResultErrorPayload {
    kind: AiErrorKind,
    message: String,
}

#[derive(Debug, Clone, Serialize)]
struct KeyStatus {
    gemini_configured: bool,
    groq_configured: bool,
}

#[derive(Debug, Clone, Serialize)]
struct StreamTokenPayload {
    id: u64,
    delta: String,
}

#[derive(Debug, Clone, Serialize)]
struct StreamErrorPayload {
    id: u64,
    kind: AiErrorKind,
    message: String,
}

struct PanelState {
    next_id: u64,
    messages: Vec<ChatMessage>,
    provider: LlmProvider,
    streaming: bool,
    cancel_tx: Option<watch::Sender<bool>>,
    last_activity: Instant,
    open_settings_on_mount: bool,
    result: Option<ResultCardSnapshot>,
}

impl PanelState {
    fn new(provider: LlmProvider) -> Self {
        Self {
            next_id: 1,
            messages: Vec::new(),
            provider,
            streaming: false,
            cancel_tx: None,
            last_activity: Instant::now(),
            open_settings_on_mount: false,
            result: None,
        }
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }
}

struct AppState {
    config: Mutex<AppConfig>,
    panel: Arc<Mutex<PanelState>>,
    transport: ReqwestTransport,
    captured_screen: Mutex<Option<CapturedScreen>>,
    captured_bmp: Mutex<Option<Vec<u8>>>,
    captured_target: Mutex<Option<CapturedTarget>>,
    last_external_target: Mutex<Option<(isize, String)>>,
    typing_cancel: Arc<AtomicBool>,
    dictation_active: Arc<AtomicBool>,
    dictation_cancel: Arc<AtomicBool>,
    dictation_stop_tx: Mutex<Option<oneshot::Sender<()>>>,
    dictation_phase: Mutex<String>,
    dictation_pcm_buf: Arc<Mutex<Vec<f32>>>,
    dictation_web_rms: Arc<AtomicU32>,
    notes_pending_text: Mutex<Option<String>>,
    settings_last_activity: Mutex<Instant>,
    notes_last_activity: Mutex<Instant>,
    whisper_engine: Arc<Mutex<Option<WhisperSttEngine>>>,
    whisper_last_used: Arc<Mutex<Instant>>,
    streaming_stt_engine: Arc<Mutex<Option<StreamingSttEngine>>>,
    streaming_stt_last_used: Arc<Mutex<Instant>>,
    parakeet_engine: Arc<Mutex<Option<ParakeetOfflineEngine>>>,
    kokoro_engine: Arc<Mutex<Option<KokoroTtsEngine>>>,
    kokoro_last_used: Arc<Mutex<Instant>>,
    tts_cancel: Arc<AtomicBool>,
    pending_close_app: Mutex<Option<String>>,
    wake_word_running: Arc<AtomicBool>,
    last_dictation_hwnd: Mutex<Option<isize>>,
    last_listening_placement: Mutex<Option<PlacementPayload>>,
    last_panel_placement: Mutex<Option<PlacementPayload>>,
    last_do_placement: Mutex<Option<PlacementPayload>>,
    panel_non_activating: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
struct ConfirmCloseInfo {
    app_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NoteEntry {
    id: String,
    title: String,
    html: String,
    updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
struct NotesBootstrap {
    pending_text: Option<String>,
    notes: Vec<NoteEntry>,
}

#[derive(Debug, Clone, Serialize)]
struct ShortcutSummary {
    dictate_hotkey: String,
    ask_hotkey: String,
    do_hotkey: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
struct PlacementPayload {
    flipped_up: bool,
    tail_x: i32,
}

#[derive(Debug, Clone, Serialize)]
struct ListeningStatePayload {
    phase: String,
    target_title: Option<String>,
    live_text: Option<String>,
    committed_text: Option<String>,
    pending_word: Option<String>,
    first_word_ms: Option<u64>,
    mic_rms: Option<f32>,
    status_hint: Option<String>,
    word_count: Option<usize>,
    error_title: Option<String>,
    error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct SettingsSnapshot {
    active_provider: String,
    gemini_model: String,
    has_gemini_key: bool,
    dictate_hotkey: String,
    ask_hotkey: String,
    do_hotkey: String,
    capture_hotkey: String,
    toggle_hotkey: String,
    dock_edge: DockEdge,
    app_allow_list: Vec<String>,
    theme: String,
    typing_delay_ms: u64,
    accurate_dictation_mode: bool,
    wake_word_enabled: bool,
    mic_device_id: String,
    auto_update: bool,
    auto_speak_responses: bool,
    kokoro_voice: String,
    appear_ms: u64,
    disappear_ms: u64,
    result_stay_secs: f64,
    answer_stay_secs: f64,
    menu_stay_secs: f64,
    conflicts: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SaveSettingsPayload {
    active_provider: String,
    gemini_model: String,
    dictate_hotkey: String,
    ask_hotkey: String,
    do_hotkey: String,
    capture_hotkey: String,
    toggle_hotkey: String,
    dock_edge: DockEdge,
    app_allow_list: Vec<String>,
    theme: String,
    typing_delay_ms: u64,
    accurate_dictation_mode: bool,
    wake_word_enabled: bool,
    mic_device_id: String,
    auto_update: bool,
    auto_speak_responses: bool,
    kokoro_voice: String,
    appear_ms: u64,
    disappear_ms: u64,
    result_stay_secs: f64,
    answer_stay_secs: f64,
    menu_stay_secs: f64,
}

fn apply_no_activate_window(win: &WebviewWindow) {
    if let Ok(hwnd) = win.hwnd() {
        apply_no_activate(hwnd.0 as isize);
    }
}

fn set_window_activatable_for(win: &WebviewWindow, activatable: bool) {
    if let Ok(hwnd) = win.hwnd() {
        set_window_activatable(hwnd.0 as isize, activatable);
    }
}

fn capture_target_now(app: &tauri::AppHandle) -> Option<CapturedTarget> {
    let captured = capture_target_before_ui();
    let state = app.state::<AppState>();
    if let Some(ref c) = captured {
        if let Ok(mut g) = state.captured_target.lock() {
            *g = Some(c.clone());
        }
        if let Ok(mut t) = state.last_external_target.lock() {
            *t = Some((c.hwnd, c.title.clone()));
        }
    } else if let Ok(mut g) = state.captured_target.lock() {
        *g = None;
    }
    captured
}

#[derive(Debug, Clone, Serialize)]
struct ToastProgress {
    target: String,
    preview: String,
    pct: u8,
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

fn position_panel(app: &tauri::AppHandle, cfg: &AppConfig) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    let work = primary_work_area();
    let mas = mascot_window_bounds(
        &work,
        cfg.dock_edge,
        cfg.vertical_ratio,
        MASCOT_LOGICAL_W,
        MASCOT_LOGICAL_H,
    );
    let rect = panel_window_bounds(
        &work,
        &mas,
        cfg.dock_edge,
        PANEL_LOGICAL_W,
        PANEL_LOGICAL_H,
    );
    let _ = panel.set_size(PhysicalSize::new(rect.width as u32, rect.height as u32));
    let _ = panel.set_position(PhysicalPosition::new(rect.x, rect.y));
}

const TRANSIENT_POPUP_LABELS: [&str; 6] = ["menu", "listening", "panel", "do", "confirm", "overlay"];

/// v3 Frame 1 rule: at most one transient popup open at a time.
fn close_other_transient_popups(app: &tauri::AppHandle, keep_label: &str) {
    for lbl in TRANSIENT_POPUP_LABELS {
        if lbl != keep_label
            && let Some(win) = app.get_webview_window(lbl)
        {
            let _ = win.close();
        }
    }
    #[cfg(debug_assertions)]
    {
        let open_count = TRANSIENT_POPUP_LABELS
            .iter()
            .filter(|lbl| **lbl != keep_label && app.get_webview_window(lbl).is_some())
            .count();
        debug_assert!(open_count == 0, "v3 invariant violated: {open_count} extra transient popups open");
    }
}

fn open_do_window(app: &tauri::AppHandle) -> Result<(), String> {
    close_other_transient_popups(app, "do");
    let state = app.state::<AppState>();
    let target = capture_target_now(app);
    let anchor = target
        .as_ref()
        .map(|t| capture_caret_anchor_rect(t.hwnd))
        .unwrap_or_else(|| capture_caret_anchor_rect(0));
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let do_w = cfg.do_w.clamp(280, 900);
    let do_h = cfg.do_h.clamp(180, 700);
    let work = work_area_for_rect(&anchor);
    let placement = place_popup_in_work_area(
        &work,
        anchor,
        do_w,
        do_h,
        POPUP_SHADOW_PAD,
    );
    let pl_payload = PlacementPayload {
        flipped_up: placement.flipped_up,
        tail_x: placement.tail_x,
    };
    if let Ok(mut g) = state.last_do_placement.lock() {
        *g = Some(pl_payload);
    }

    if let Some(win) = app.get_webview_window("do") {
        let _ = win.set_size(PhysicalSize::new(
            placement.win_w as u32,
            placement.win_h as u32,
        ));
        let _ = win.set_position(PhysicalPosition::new(placement.win_x, placement.win_y));
        set_window_activatable_for(&win, true);
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit_to("do", "do:placement", pl_payload);
        return Ok(());
    }

    let scale = work.dpi.max(96) as f64 / 96.0;
    let logical_w = (placement.popup_w + placement.shadow_pad * 2) as f64;
    let logical_h = (placement.popup_h + placement.shadow_pad * 2) as f64;
    let win = WebviewWindowBuilder::new(app, "do", WebviewUrl::App("do.html".into()))
        .title("Pokey Do")
        .inner_size(logical_w, logical_h)
        .position(placement.win_x as f64 / scale, placement.win_y as f64 / scale)
        .visible(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .build()
        .map_err(|e| e.to_string())?;
    set_window_activatable_for(&win, true);
    let _ = win.set_focus();
    let _ = app.emit_to("do", "do:placement", pl_payload);
    Ok(())
}

fn open_or_focus_panel(app: &tauri::AppHandle, open_settings_flag: bool) -> Result<(), String> {
    if open_settings_flag {
        return open_settings_window(app);
    }
    open_popup_anchored(app, None, false)
}

fn open_popup_anchored(
    app: &tauri::AppHandle,
    anchor_opt: Option<PhysicalRect>,
    non_activating: bool,
) -> Result<(), String> {
    close_other_transient_popups(app, "panel");
    let state = app.state::<AppState>();
    let target = capture_target_now(app);
    if let Ok(mut p) = state.panel.lock() {
        p.touch();
    }

    let anchor = anchor_opt.unwrap_or_else(|| {
        target
            .as_ref()
            .map(|t| capture_caret_anchor_rect(t.hwnd))
            .unwrap_or_else(|| capture_caret_anchor_rect(0))
    });
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let panel_w = cfg.panel_w.clamp(280, 900);
    let panel_h = cfg.panel_h.clamp(220, 900);
    let work = work_area_for_rect(&anchor);
    let placement = place_popup_in_work_area(
        &work,
        anchor,
        panel_w,
        panel_h,
        POPUP_SHADOW_PAD,
    );
    let pl_payload = PlacementPayload {
        flipped_up: placement.flipped_up,
        tail_x: placement.tail_x,
    };
    if let Ok(mut g) = state.last_panel_placement.lock() {
        *g = Some(pl_payload);
    }
    state
        .panel_non_activating
        .store(non_activating, Ordering::Relaxed);

    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.set_size(PhysicalSize::new(
            placement.win_w as u32,
            placement.win_h as u32,
        ));
        let _ = panel.set_position(PhysicalPosition::new(placement.win_x, placement.win_y));
        let _ = panel.show();
        let _ = app.emit_to("panel", "panel:placement", pl_payload);
        if non_activating {
            set_window_activatable_for(&panel, false);
        } else {
            set_window_activatable_for(&panel, true);
            let _ = panel.set_focus();
        }
        return Ok(());
    }

    let scale = work.dpi.max(96) as f64 / 96.0;
    let logical_x = placement.win_x as f64 / scale;
    let logical_y = placement.win_y as f64 / scale;
    let logical_w = (placement.popup_w + placement.shadow_pad * 2) as f64;
    let logical_h = (placement.popup_h + placement.shadow_pad * 2) as f64;

    let mut builder = WebviewWindowBuilder::new(app, "panel", WebviewUrl::App("panel.html".into()))
        .title("Pokey")
        .inner_size(logical_w, logical_h)
        .position(logical_x, logical_y)
        .visible(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true);
    if non_activating {
        builder = builder.focusable(false).focused(false);
    }
    let win = builder.build().map_err(|e| e.to_string())?;
    if non_activating {
        apply_no_activate_window(&win);
    } else {
        set_window_activatable_for(&win, true);
        let _ = win.set_focus();
    }
    let _ = app.emit_to("panel", "panel:placement", pl_payload);
    Ok(())
}

fn open_or_toggle_menu(app: &tauri::AppHandle) {
    if let Some(menu_win) = app.get_webview_window("menu") {
        let _ = menu_win.close();
        let _ = app.emit_to("mascot", "mascot:dock", ());
        return;
    }
    close_other_transient_popups(app, "menu");
    let _ = capture_target_now(app);
    let _ = app.emit_to("mascot", "mascot:open", ());

    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(16)).await;
        if app_h.get_webview_window("menu").is_some() {
            return;
        }
        let state = app_h.state::<AppState>();
        let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
        let work = primary_work_area();
        let mas = mascot_window_bounds(
            &work,
            cfg.dock_edge,
            cfg.vertical_ratio,
            MASCOT_LOGICAL_W,
            MASCOT_LOGICAL_H,
        );
        let rect = panel_window_bounds(&work, &mas, cfg.dock_edge, MENU_LOGICAL_W, MENU_LOGICAL_H);
        let scale = work.dpi.max(96) as f64 / 96.0;

        if let Ok(win) = WebviewWindowBuilder::new(&app_h, "menu", WebviewUrl::App("menu.html".into()))
            .title("Mini Jarvis Menu")
            .inner_size(MENU_LOGICAL_W as f64, MENU_LOGICAL_H as f64)
            .position(rect.x as f64 / scale, rect.y as f64 / scale)
            .visible(true)
            .decorations(false)
            .transparent(true)
        .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .resizable(false)
            .build()
        {
            apply_no_activate_window(&win);
        }
    });
}

fn open_settings_window(app: &tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Ok(mut t) = state.settings_last_activity.lock() {
        *t = Instant::now();
    }
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let sw = cfg.settings_w.clamp(360, 1000);
    let sh = cfg.settings_h.clamp(400, 1000);
    let work = primary_work_area();
    let rect = centered_window_bounds(&work, sw, sh);
    let scale = work.dpi.max(96) as f64 / 96.0;
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Mini Jarvis Settings")
        .inner_size(sw as f64, sh as f64)
        .position(rect.x as f64 / scale, rect.y as f64 / scale)
        .visible(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn open_notes_with_text(app: &tauri::AppHandle, text: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Ok(mut t) = state.notes_last_activity.lock() {
        *t = Instant::now();
    }
    if let Some(ref txt) = text
        && let Ok(mut pending) = state.notes_pending_text.lock()
    {
        *pending = Some(txt.clone());
    }
    if let Some(win) = app.get_webview_window("notes") {
        let _ = win.show();
        let _ = win.set_focus();
        if let Some(txt) = text {
            let _ = win.emit("notes:insert-text", txt);
        }
        return Ok(());
    }
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let nw = cfg.notes_w.clamp(360, 1200);
    let nh = cfg.notes_h.clamp(300, 1000);
    let work = primary_work_area();
    let rect = centered_window_bounds(&work, nw, nh);
    let scale = work.dpi.max(96) as f64 / 96.0;
    WebviewWindowBuilder::new(app, "notes", WebviewUrl::App("notes.html".into()))
        .title("Mini Jarvis Notes")
        .inner_size(nw as f64, nh as f64)
        .position(rect.x as f64 / scale, rect.y as f64 / scale)
        .visible(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn show_notice_toast(app: &tauri::AppHandle, title: &str, msg: &str) {
    let app_h = app.clone();
    let title = title.to_string();
    let msg = msg.to_string();
    tauri::async_runtime::spawn(async move {
        let work = primary_work_area();
        let trect = toast_window_bounds(&work, 380, 110);
        let scale = work.dpi.max(96) as f64 / 96.0;
        if let Ok(win) = WebviewWindowBuilder::new(&app_h, "toast", WebviewUrl::App("toast.html".into()))
            .title("Mini Jarvis Notice")
            .inner_size(380.0, 110.0)
            .position(trect.x as f64 / scale, trect.y as f64 / scale)
            .decorations(false)
            .transparent(true)
        .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focusable(false)
            .focused(false)
            .resizable(false)
            .build()
        {
            apply_no_activate_window(&win);
            let _ = win.emit(
                "toast:progress",
                ToastProgress {
                    target: title,
                    preview: msg,
                    pct: 100,
                },
            );
            tokio::time::sleep(Duration::from_millis(2200)).await;
            let _ = win.close();
        }
    });
}

fn trigger_dictate(app: &tauri::AppHandle, from_menu: bool) {
    close_other_transient_popups(app, "listening");
    let state = app.state::<AppState>();
    if state.dictation_active.load(Ordering::Relaxed) {
        if let Ok(mut tx_opt) = state.dictation_stop_tx.lock()
            && let Some(tx) = tx_opt.take()
        {
            let _ = tx.send(());
        }
        return;
    }

    let target = if from_menu {
        state
            .captured_target
            .lock()
            .ok()
            .and_then(|g| g.clone())
    } else {
        capture_target_now(app)
    };

    state.dictation_active.store(true, Ordering::Relaxed);
    state.dictation_cancel.store(false, Ordering::Relaxed);
    if let Ok(mut ph) = state.dictation_phase.lock() {
        *ph = "listening".to_string();
    }
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    if let Ok(mut slot) = state.dictation_stop_tx.lock() {
        *slot = Some(stop_tx);
    }

    let _ = app.emit_to("mascot", "mascot:listening", true);

    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(16)).await;
        let state = app_h.state::<AppState>();
        let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
        let initial_anchor = target
            .as_ref()
            .map(|t| capture_caret_anchor_rect(t.hwnd))
            .unwrap_or_else(|| capture_caret_anchor_rect(0));
        let work = work_area_for_rect(&initial_anchor);
        let placement = place_popup_in_work_area(
            &work,
            initial_anchor,
            LISTENING_LOGICAL_W,
            LISTENING_LOGICAL_H,
            POPUP_SHADOW_PAD,
        );
        let pl_payload = PlacementPayload {
            flipped_up: placement.flipped_up,
            tail_x: placement.tail_x,
        };
        if let Ok(mut g) = state.last_listening_placement.lock() {
            *g = Some(pl_payload);
        }
        let scale = work.dpi.max(96) as f64 / 96.0;
        let logical_w = (placement.popup_w + placement.shadow_pad * 2) as f64;
        let logical_h = (placement.popup_h + placement.shadow_pad * 2) as f64;

        if let Ok(win) =
            WebviewWindowBuilder::new(&app_h, "listening", WebviewUrl::App("listening.html".into()))
                .title("Mini Jarvis Listening")
                .inner_size(logical_w, logical_h)
                .position(placement.win_x as f64 / scale, placement.win_y as f64 / scale)
                .visible(true)
                .decorations(false)
                .transparent(true)
                .shadow(false)
        .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .focusable(false)
                .focused(false)
                .resizable(false)
                .build()
        {
            apply_no_activate_window(&win);
            let _ = app_h.emit_to("listening", "listening:placement", pl_payload);
        }

        // Enforce optional allow-list and password-field check before opening the mic.
        if !cfg.app_allow_list.is_empty() {
            let allowed = target.as_ref().is_some_and(|t| {
                let lower = t.title.to_ascii_lowercase();
                cfg.app_allow_list
                    .iter()
                    .any(|pat| lower.contains(&pat.to_ascii_lowercase()))
            });
            if !allowed {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                show_notice_toast(
                    &app_h,
                    "Dictation blocked",
                    "Target app is not in your allow-list.",
                );
                return;
            }
        }
        if let Some(ref t) = target
            && t.focus_kind == FocusKind::Password
        {
            if let Some(w) = app_h.get_webview_window("listening") {
                let _ = w.close();
            }
            let _ = app_h.emit_to("mascot", "mascot:listening", false);
            state.dictation_active.store(false, Ordering::Relaxed);
            show_notice_toast(
                &app_h,
                "Password field",
                "Refusing to dictate into a password field.",
            );
            return;
        }

        let target_title = target.as_ref().map(|t| t.title.clone());

        let use_parakeet = cfg.accurate_dictation_mode && parakeet_is_installed(&models_dir());
        if !use_parakeet {
            let _ = app_h.emit_to(
                "listening",
                "listening:state",
                ListeningStatePayload {
                    phase: "listening".to_string(),
                    target_title: target_title.clone(),
                    live_text: None,
                    committed_text: None,
                    pending_word: None,
                    first_word_ms: None,
                    mic_rms: Some(0.0),
                    status_hint: Some("Loading speech model...".to_string()),
                    word_count: None,
                    error_title: None,
                    error_message: None,
                },
            );

            // S1 Live Streaming Dictation (sherpa-onnx streaming transducer)
            let model_dir = match ensure_streaming_stt_models(&models_dir()).await {
                Ok(d) => d,
                Err(e) => {
                    if let Some(w) = app_h.get_webview_window("listening") {
                        let _ = w.close();
                    }
                    let _ = app_h.emit_to("mascot", "mascot:listening", false);
                    state.dictation_active.store(false, Ordering::Relaxed);
                    show_notice_toast(&app_h, "Streaming STT model download failed", &e.to_string());
                    return;
                }
            };

            if state.dictation_cancel.load(Ordering::Relaxed) {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                return;
            }

            let stt_arc = state.streaming_stt_engine.clone();
            let stt_ts_arc = state.streaming_stt_last_used.clone();
            let load_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
                let mut guard = stt_arc.lock().map_err(|_| "streaming stt lock poisoned".to_string())?;
                if guard.is_none() {
                    let eng = StreamingSttEngine::load(&model_dir).map_err(|e| e.to_string())?;
                    *guard = Some(eng);
                }
                if let Ok(mut ts) = stt_ts_arc.lock() {
                    *ts = Instant::now();
                }
                Ok(())
            })
            .await;

            if state.dictation_cancel.load(Ordering::Relaxed) {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                return;
            }

            if !matches!(load_res, Ok(Ok(()))) {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                show_notice_toast(&app_h, "Streaming STT load failed", "Could not initialize sherpa-onnx.");
                return;
            }

            if let Ok(mut buf) = state.dictation_pcm_buf.lock() {
                buf.clear();
            }
            state.dictation_web_rms.store(0, Ordering::Relaxed);

            let stream_opt = state
                .streaming_stt_engine
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|e| e.create_stream()));
            let Some(stream) = stream_opt else {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                return;
            };

            let _ = app_h.emit_to(
                "listening",
                "listening:state",
                ListeningStatePayload {
                    phase: "listening".to_string(),
                    target_title: target_title.clone(),
                    live_text: None,
                    committed_text: None,
                    pending_word: None,
                    first_word_ms: None,
                    mic_rms: Some(0.0),
                    status_hint: Some("Listening".to_string()),
                    word_count: None,
                    error_title: None,
                    error_message: None,
                },
            );

            let session_start = Instant::now();
            let mut first_word_ms: Option<u64> = None;
            let mut committer = StreamingCommitter::new();
            let mut committed_all = String::new();
            let mut last_partial = String::new();
            let mut empty_chunk_ticks: u32 = 0;
            let mut quiet_ticks: u32 = 0;
            let mut tick_count: u32 = 0;
            let mut stop_rx = stop_rx;
            let mut interval = tokio::time::interval(Duration::from_millis(80));
            let max_deadline = tokio::time::sleep(Duration::from_secs(60));
            tokio::pin!(max_deadline);

            loop {
                tokio::select! {
                    _ = &mut stop_rx => break,
                    _ = &mut max_deadline => break,
                    _ = interval.tick() => {
                        if state.dictation_cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        tick_count = tick_count.wrapping_add(1);
                        let mut chunk = state
                            .dictation_pcm_buf
                            .lock()
                            .map(|mut g| std::mem::take(&mut *g))
                            .unwrap_or_default();
                        let rms = f32::from_bits(state.dictation_web_rms.load(Ordering::Relaxed));
                        if chunk.is_empty() {
                            empty_chunk_ticks = empty_chunk_ticks.saturating_add(1);
                            if empty_chunk_ticks >= 25 && tick_count.is_multiple_of(4) {
                                let _ = app_h.emit_to(
                                    "listening",
                                    "listening:state",
                                    ListeningStatePayload {
                                        phase: "listening".to_string(),
                                        target_title: target_title.clone(),
                                        live_text: if last_partial.is_empty() { None } else { Some(last_partial.clone()) },
                                        committed_text: if committed_all.is_empty() { None } else { Some(committed_all.clone()) },
                                        pending_word: None,
                                        first_word_ms,
                                        mic_rms: Some(0.0),
                                        status_hint: Some("Waiting for mic audio...".to_string()),
                                        word_count: None,
                                        error_title: None,
                                        error_message: None,
                                    },
                                );
                            }
                            continue;
                        }
                        empty_chunk_ticks = 0;
                        if rms < 0.0005 {
                            quiet_ticks = quiet_ticks.saturating_add(1);
                        } else {
                            quiet_ticks = 0;
                        }

                        boost_quiet_mic(&mut chunk);

                        let (partial_text, is_endpoint) = {
                            let guard = state.streaming_stt_engine.lock();
                            if let Ok(g) = guard && let Some(eng) = g.as_ref() {
                                if let Ok(mut ts) = state.streaming_stt_last_used.lock() {
                                    *ts = Instant::now();
                                }
                                let res = eng.decode_chunk(&stream, &chunk);
                                if res.1 {
                                    eng.reset_stream(&stream);
                                }
                                res
                            } else {
                                (String::new(), false)
                            }
                        };

                        let mut delta = committer.on_partial(&partial_text);
                        if is_endpoint {
                            let tail = committer.flush_utterance(&partial_text);
                            if !tail.is_empty() {
                                delta.push_str(&tail);
                            }
                        }

                        if !delta.is_empty() {
                            committed_all.push_str(&delta);
                            if first_word_ms.is_none() {
                                first_word_ms = Some(session_start.elapsed().as_millis() as u64);
                            }
                        }

                        let pending_word = if is_endpoint {
                            None
                        } else {
                            partial_text.split_whitespace().last().map(ToString::to_string)
                        };

                        let text_changed = partial_text != last_partial || !delta.is_empty();
                        if text_changed || tick_count.is_multiple_of(2) {
                            last_partial = partial_text.clone();
                            let hint = if first_word_ms.is_none() && quiet_ticks >= 45 {
                                Some("Mic quiet — check Settings > Microphone".to_string())
                            } else {
                                Some("Listening".to_string())
                            };
                            let _ = app_h.emit_to(
                                "listening",
                                "listening:state",
                                ListeningStatePayload {
                                    phase: "listening".to_string(),
                                    target_title: target_title.clone(),
                                    live_text: Some(partial_text),
                                    committed_text: if committed_all.is_empty() { None } else { Some(committed_all.clone()) },
                                    pending_word,
                                    first_word_ms,
                                    mic_rms: Some(rms),
                                    status_hint: hint,
                                    word_count: None,
                                    error_title: None,
                                    error_message: None,
                                },
                            );
                        }

                        if !delta.is_empty() {
                            match &target {
                                Some(t) if matches!(t.focus_kind, FocusKind::Editable | FocusKind::Uncertain) => {
                                    if is_target_still_valid(t.hwnd) {
                                        let cancel_flag = state.typing_cancel.clone();
                                        let hwnd = t.hwnd;
                                        let res = tokio::task::spawn_blocking(move || {
                                            type_into_window_with_delay(Some(hwnd), &delta, 0, &cancel_flag, |_, _| {})
                                        }).await;
                                        if let Ok(Err(e)) = res {
                                            show_notice_toast(&app_h, "Dictation typing blocked", &e.to_string());
                                        }
                                        // P2-A2: re-place listening popup only when a word commits.
                                        let new_anchor = capture_caret_anchor_rect(t.hwnd);
                                        let w = work_area_for_rect(&new_anchor);
                                        let np = place_popup_in_work_area(
                                            &w,
                                            new_anchor,
                                            LISTENING_LOGICAL_W,
                                            LISTENING_LOGICAL_H,
                                            POPUP_SHADOW_PAD,
                                        );
                                        if let Some(lw) = app_h.get_webview_window("listening") {
                                            let _ = lw.set_position(PhysicalPosition::new(np.win_x, np.win_y));
                                            let _ = app_h.emit_to(
                                                "listening",
                                                "listening:placement",
                                                PlacementPayload {
                                                    flipped_up: np.flipped_up,
                                                    tail_x: np.tail_x,
                                                },
                                            );
                                        }
                                    }
                                }
                                _ => {
                                    let _ = open_notes_with_text(&app_h, Some(delta));
                                }
                            }
                        }
                    }
                }
            }

            let remaining = state
                .dictation_pcm_buf
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if !state.dictation_cancel.load(Ordering::Relaxed) {
                let final_text = {
                    let guard = state.streaming_stt_engine.lock();
                    if let Ok(g) = guard && let Some(eng) = g.as_ref() {
                        if !remaining.is_empty() {
                            let _ = eng.decode_chunk(&stream, &remaining);
                        }
                        eng.finish_stream(&stream)
                    } else {
                        String::new()
                    }
                };
                let tail = committer.flush_utterance(&final_text);
                if !tail.is_empty() {
                    committed_all.push_str(&tail);
                    match &target {
                        Some(t) if matches!(t.focus_kind, FocusKind::Editable | FocusKind::Uncertain) => {
                            if is_target_still_valid(t.hwnd) {
                                let cancel_flag = state.typing_cancel.clone();
                                let hwnd = t.hwnd;
                                let _ = tokio::task::spawn_blocking(move || {
                                    type_into_window_with_delay(Some(hwnd), &tail, 0, &cancel_flag, |_, _| {})
                                }).await;
                            }
                        }
                        _ => {
                            let _ = open_notes_with_text(&app_h, Some(tail));
                        }
                    }
                }
            }

            let words_typed = committed_all.split_whitespace().count();
            if !state.dictation_cancel.load(Ordering::Relaxed) && words_typed > 0 {
                if let Ok(mut lh) = state.last_dictation_hwnd.lock() {
                    *lh = target.as_ref().map(|t| t.hwnd);
                }
                let _ = app_h.emit_to("mascot", "mascot:state", "success");
                let _ = app_h.emit_to(
                    "listening",
                    "listening:state",
                    ListeningStatePayload {
                        phase: "done".to_string(),
                        target_title: target_title.clone(),
                        live_text: None,
                        committed_text: None,
                        pending_word: None,
                        first_word_ms,
                        mic_rms: Some(0.0),
                        status_hint: None,
                        word_count: Some(words_typed),
                        error_title: None,
                        error_message: None,
                    },
                );
                state.dictation_active.store(false, Ordering::Relaxed);
                let stay_ms = (cfg.result_stay_secs * 1000.0).round().max(500.0) as u64;
                let out_ms = cfg.disappear_ms.clamp(80, 600);
                tokio::time::sleep(Duration::from_millis(stay_ms)).await;
                let _ = app_h.emit_to("listening", "listening:closing", ());
                tokio::time::sleep(Duration::from_millis(out_ms)).await;
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                return;
            }

            if let Some(w) = app_h.get_webview_window("listening") {
                let _ = app_h.emit_to("listening", "listening:closing", ());
                tokio::time::sleep(Duration::from_millis(180)).await;
                let _ = w.close();
            }
            let _ = app_h.emit_to("mascot", "mascot:listening", false);
            state.dictation_active.store(false, Ordering::Relaxed);
            return;
        }

        // Accurate mode: Live-streaming Parakeet TDT 0.6B v3 with StreamingCommitter.
        let _ = app_h.emit_to(
            "listening",
            "listening:state",
            ListeningStatePayload {
                phase: "listening".to_string(),
                target_title: target_title.clone(),
                live_text: None,
                committed_text: None,
                pending_word: None,
                first_word_ms: None,
                mic_rms: Some(0.0),
                status_hint: Some("Loading Parakeet TDT v3...".to_string()),
                word_count: None,
                error_title: None,
                error_message: None,
            },
        );

        let pdir = match ensure_parakeet_models_with_progress(&models_dir(), |_, _| {}).await {
            Ok(d) => d,
            Err(e) => {
                if let Some(w) = app_h.get_webview_window("listening") {
                    let _ = w.close();
                }
                let _ = app_h.emit_to("mascot", "mascot:listening", false);
                state.dictation_active.store(false, Ordering::Relaxed);
                show_notice_toast(&app_h, "Parakeet download failed", &e.to_string());
                return;
            }
        };

        let parakeet_arc = state.parakeet_engine.clone();
        let p_load = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let mut guard = parakeet_arc
                .lock()
                .map_err(|_| "parakeet lock poisoned".to_string())?;
            if guard.is_none() {
                let eng = ParakeetOfflineEngine::load(&pdir).map_err(|e| e.to_string())?;
                *guard = Some(eng);
            }
            Ok(())
        })
        .await;

        if state.dictation_cancel.load(Ordering::Relaxed) {
            if let Some(w) = app_h.get_webview_window("listening") {
                let _ = w.close();
            }
            let _ = app_h.emit_to("mascot", "mascot:listening", false);
            state.dictation_active.store(false, Ordering::Relaxed);
            return;
        }

        if !matches!(p_load, Ok(Ok(()))) {
            if let Some(w) = app_h.get_webview_window("listening") {
                let _ = w.close();
            }
            let _ = app_h.emit_to("mascot", "mascot:listening", false);
            state.dictation_active.store(false, Ordering::Relaxed);
            show_notice_toast(&app_h, "Parakeet load failed", "Could not initialize Parakeet TDT v3.");
            return;
        }

        if let Ok(mut buf) = state.dictation_pcm_buf.lock() {
            buf.clear();
        }
        state.dictation_web_rms.store(0, Ordering::Relaxed);

        let _ = app_h.emit_to(
            "listening",
            "listening:state",
            ListeningStatePayload {
                phase: "listening".to_string(),
                target_title: target_title.clone(),
                live_text: None,
                committed_text: None,
                pending_word: None,
                first_word_ms: None,
                mic_rms: Some(0.0),
                status_hint: Some("Listening (Parakeet TDT v3)".to_string()),
                word_count: None,
                error_title: None,
                error_message: None,
            },
        );

        let session_start = Instant::now();
        let mut first_word_ms: Option<u64> = None;
        let mut committer = StreamingCommitter::new();
        let mut committed_all = String::new();
        let mut last_partial = String::new();
        let mut utt_pcm: Vec<f32> = Vec::new();
        let mut has_speech = false;
        let mut silent_ticks: u32 = 0;
        let mut tick_count: u32 = 0;
        let mut last_decode_at = Instant::now();
        let mut stop_rx = stop_rx;
        let mut interval = tokio::time::interval(Duration::from_millis(80));
        let max_deadline = tokio::time::sleep(Duration::from_secs(60));
        tokio::pin!(max_deadline);

        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                _ = &mut max_deadline => break,
                _ = interval.tick() => {
                    if state.dictation_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    tick_count = tick_count.wrapping_add(1);
                    let mut chunk = state
                        .dictation_pcm_buf
                        .lock()
                        .map(|mut g| std::mem::take(&mut *g))
                        .unwrap_or_default();
                    let rms = f32::from_bits(state.dictation_web_rms.load(Ordering::Relaxed));
                    if !chunk.is_empty() {
                        let peak = chunk.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
                        if rms >= 0.006 || peak >= 0.015 {
                            has_speech = true;
                            silent_ticks = 0;
                        } else {
                            silent_ticks = silent_ticks.saturating_add(1);
                        }
                        boost_quiet_mic(&mut chunk);
                        utt_pcm.extend_from_slice(&chunk);
                    }

                    let is_pause = has_speech && silent_ticks >= 7;
                    let is_cap = utt_pcm.len() >= 16_000 * 10;
                    let should_decode = has_speech
                        && utt_pcm.len() >= 6400
                        && (is_pause || is_cap || last_decode_at.elapsed() >= Duration::from_millis(800));

                    let mut delta = String::new();
                    let mut partial_text = last_partial.clone();
                    if should_decode {
                        last_decode_at = Instant::now();
                        let pcm_snap = utt_pcm.clone();
                        let pk_arc = state.parakeet_engine.clone();
                        if let Ok(Ok(txt)) = tokio::task::spawn_blocking(move || -> Result<String, String> {
                            let g = pk_arc.lock().map_err(|_| "parakeet lock".to_string())?;
                            let eng = g.as_ref().ok_or_else(|| "parakeet missing".to_string())?;
                            eng.transcribe_16k(&pcm_snap).map_err(|e| e.to_string())
                        }).await {
                            partial_text = txt;
                            delta = committer.on_partial(&partial_text);
                            if is_pause || is_cap {
                                let tail = committer.flush_utterance(&partial_text);
                                if !tail.is_empty() {
                                    delta.push_str(&tail);
                                }
                                utt_pcm.clear();
                                has_speech = false;
                                silent_ticks = 0;
                                last_partial.clear();
                            } else {
                                last_partial = partial_text.clone();
                            }
                        }
                    }

                    if !delta.is_empty() {
                        committed_all.push_str(&delta);
                        if first_word_ms.is_none() {
                            first_word_ms = Some(session_start.elapsed().as_millis() as u64);
                        }
                    }

                    if !delta.is_empty() || tick_count.is_multiple_of(2) {
                        let pending_word = if is_pause {
                            None
                        } else {
                            partial_text.split_whitespace().last().map(ToString::to_string)
                        };
                        let _ = app_h.emit_to(
                            "listening",
                            "listening:state",
                            ListeningStatePayload {
                                phase: "listening".to_string(),
                                target_title: target_title.clone(),
                                live_text: if partial_text.is_empty() { None } else { Some(partial_text) },
                                committed_text: if committed_all.is_empty() { None } else { Some(committed_all.clone()) },
                                pending_word,
                                first_word_ms,
                                mic_rms: Some(rms),
                                status_hint: Some("Listening (Parakeet TDT v3)".to_string()),
                                word_count: None,
                                error_title: None,
                                error_message: None,
                            },
                        );
                    }

                    if !delta.is_empty() {
                        match &target {
                            Some(t) if matches!(t.focus_kind, FocusKind::Editable | FocusKind::Uncertain) => {
                                if is_target_still_valid(t.hwnd) {
                                    let cancel_flag = state.typing_cancel.clone();
                                    let hwnd = t.hwnd;
                                    let res = tokio::task::spawn_blocking(move || {
                                        type_into_window_with_delay(Some(hwnd), &delta, 0, &cancel_flag, |_, _| {})
                                    }).await;
                                    if let Ok(Err(e)) = res {
                                        show_notice_toast(&app_h, "Dictation typing blocked", &e.to_string());
                                    }
                                    let new_anchor = capture_caret_anchor_rect(t.hwnd);
                                    let w = work_area_for_rect(&new_anchor);
                                    let np = place_popup_in_work_area(
                                        &w,
                                        new_anchor,
                                        LISTENING_LOGICAL_W,
                                        LISTENING_LOGICAL_H,
                                        POPUP_SHADOW_PAD,
                                    );
                                    if let Some(lw) = app_h.get_webview_window("listening") {
                                        let _ = lw.set_position(PhysicalPosition::new(np.win_x, np.win_y));
                                        let _ = app_h.emit_to(
                                            "listening",
                                            "listening:placement",
                                            PlacementPayload {
                                                flipped_up: np.flipped_up,
                                                tail_x: np.tail_x,
                                            },
                                        );
                                    }
                                }
                            }
                            _ => {
                                let _ = open_notes_with_text(&app_h, Some(delta));
                            }
                        }
                    }
                }
            }
        }

        let remaining = state
            .dictation_pcm_buf
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if !remaining.is_empty() {
            utt_pcm.extend_from_slice(&remaining);
        }

        if !state.dictation_cancel.load(Ordering::Relaxed) && has_speech && utt_pcm.len() >= 1600 {
            let pk_arc = state.parakeet_engine.clone();
            let pcm_final = std::mem::take(&mut utt_pcm);
            if let Ok(Ok(final_text)) = tokio::task::spawn_blocking(move || -> Result<String, String> {
                let g = pk_arc.lock().map_err(|_| "parakeet lock".to_string())?;
                let eng = g.as_ref().ok_or_else(|| "parakeet missing".to_string())?;
                eng.transcribe_16k(&pcm_final).map_err(|e| e.to_string())
            }).await {
                let tail = committer.flush_utterance(&final_text);
                if !tail.is_empty() {
                    committed_all.push_str(&tail);
                    match &target {
                        Some(t) if matches!(t.focus_kind, FocusKind::Editable | FocusKind::Uncertain) => {
                            if is_target_still_valid(t.hwnd) {
                                let cancel_flag = state.typing_cancel.clone();
                                let hwnd = t.hwnd;
                                let _ = tokio::task::spawn_blocking(move || {
                                    type_into_window_with_delay(Some(hwnd), &tail, 0, &cancel_flag, |_, _| {})
                                }).await;
                            }
                        }
                        _ => {
                            let _ = open_notes_with_text(&app_h, Some(tail));
                        }
                    }
                }
            }
        }

        let words_typed = committed_all.split_whitespace().count();
        if !state.dictation_cancel.load(Ordering::Relaxed) && words_typed > 0 {
            if let Ok(mut lh) = state.last_dictation_hwnd.lock() {
                *lh = target.as_ref().map(|t| t.hwnd);
            }
            let _ = app_h.emit_to("mascot", "mascot:state", "success");
            let _ = app_h.emit_to(
                "listening",
                "listening:state",
                ListeningStatePayload {
                    phase: "done".to_string(),
                    target_title: target_title.clone(),
                    live_text: None,
                    committed_text: None,
                    pending_word: None,
                    first_word_ms,
                    mic_rms: Some(0.0),
                    status_hint: None,
                    word_count: Some(words_typed),
                    error_title: None,
                    error_message: None,
                },
            );
            state.dictation_active.store(false, Ordering::Relaxed);
            let stay_ms = (cfg.result_stay_secs * 1000.0).round().max(500.0) as u64;
            let out_ms = cfg.disappear_ms.clamp(80, 600);
            tokio::time::sleep(Duration::from_millis(stay_ms)).await;
            let _ = app_h.emit_to("listening", "listening:closing", ());
            tokio::time::sleep(Duration::from_millis(out_ms)).await;
            if let Some(w) = app_h.get_webview_window("listening") {
                let _ = w.close();
            }
            let _ = app_h.emit_to("mascot", "mascot:listening", false);
            return;
        }

        if let Some(w) = app_h.get_webview_window("listening") {
            let _ = app_h.emit_to("listening", "listening:closing", ());
            tokio::time::sleep(Duration::from_millis(180)).await;
            let _ = w.close();
        }
        let _ = app_h.emit_to("mascot", "mascot:listening", false);
        state.dictation_active.store(false, Ordering::Relaxed);
        if !state.dictation_cancel.load(Ordering::Relaxed) {
            show_notice_toast(&app_h, "No speech detected", "Try speaking a bit closer.");
        }
    });
}

fn toggle_mascot_and_panel(app: &tauri::AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.close();
        let _ = app.emit_to("mascot", "mascot:dock", ());
    } else {
        let _ = app.emit_to("mascot", "mascot:open", ());
        let _ = open_or_focus_panel(app, false);
    }
}

#[tauri::command]
fn health_check() -> String {
    let screen = mini_jarvis_os_control::primary_screen_size();
    let audio_ok = mini_jarvis_audio::pipeline_ready();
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
        apply_no_activate_window(&win);
        let _ = win.show();
    }
    cfg.dock_edge
}

#[tauri::command]
fn toggle_menu(app: tauri::AppHandle) {
    open_or_toggle_menu(&app);
}

#[tauri::command]
fn close_menu(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("menu") {
        let _ = win.close();
    }
    let _ = app.emit_to("mascot", "mascot:dock", ());
}

#[tauri::command]
fn menu_ready(state: tauri::State<'_, AppState>) -> ShortcutSummary {
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    ShortcutSummary {
        dictate_hotkey: cfg.dictate_hotkey,
        ask_hotkey: cfg.ask_hotkey,
        do_hotkey: cfg.do_hotkey,
    }
}

#[tauri::command]
fn menu_action(app: tauri::AppHandle, action: String) {
    if let Some(win) = app.get_webview_window("menu") {
        let _ = win.close();
    }
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        match action.as_str() {
            "dictate" => trigger_dictate(&app_h, true),
            "ask" => {
                let _ = open_or_focus_panel(&app_h, false);
                let _ = app_h.emit_to("panel", "panel:mode", "ask");
            }
            "do" => {
                let _ = open_do_window(&app_h);
            }
            "capture" => trigger_region_capture(&app_h),
            "settings" => {
                let _ = open_settings_window(&app_h);
            }
            _ => {}
        }
    });
}

#[tauri::command]
fn push_dictation_pcm(state: tauri::State<'_, AppState>, mut samples: Vec<f32>, rms: f32) {
    let safe_rms = if rms.is_finite() { rms.clamp(0.0, 1.0) } else { 0.0 };
    state
        .dictation_web_rms
        .store(safe_rms.to_bits(), Ordering::Relaxed);
    if !samples.is_empty()
        && let Ok(mut buf) = state.dictation_pcm_buf.lock()
    {
        for s in &mut samples {
            if !s.is_finite() {
                *s = 0.0;
            }
        }
        buf.extend_from_slice(&samples);
    }
}

#[tauri::command]
fn dictation_mic_error(app: tauri::AppHandle, state: tauri::State<'_, AppState>, title: String, message: String) {
    if let Ok(mut tx_opt) = state.dictation_stop_tx.lock() {
        let _ = tx_opt.take();
    }
    state.dictation_cancel.store(true, Ordering::Relaxed);
    state.dictation_active.store(false, Ordering::Relaxed);
    let _ = app.emit_to("mascot", "mascot:state", "error");
    let _ = app.emit_to(
        "listening",
        "listening:state",
        ListeningStatePayload {
            phase: "error".to_string(),
            target_title: None,
            live_text: None,
            committed_text: None,
            pending_word: None,
            first_word_ms: None,
            mic_rms: None,
            status_hint: None,
            word_count: None,
            error_title: Some(title),
            error_message: Some(message),
        },
    );
}

#[tauri::command]
fn get_mic_device_id(state: tauri::State<'_, AppState>) -> String {
    state
        .config
        .lock()
        .map(|g| g.mic_device_id.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn listening_ready(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> ListeningStatePayload {
    if let Ok(g) = state.last_listening_placement.lock()
        && let Some(pl) = *g
    {
        let _ = app.emit_to("listening", "listening:placement", pl);
    }
    let phase = state
        .dictation_phase
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "listening".to_string());
    let target_title = state
        .captured_target
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|t| t.title.clone()));
    ListeningStatePayload {
        phase,
        target_title,
        live_text: None,
        committed_text: None,
        pending_word: None,
        first_word_ms: None,
        mic_rms: None,
        status_hint: None,
        word_count: None,
        error_title: None,
        error_message: None,
    }
}

#[tauri::command]
fn retry_dictation(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("listening") {
        let _ = w.close();
    }
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        trigger_dictate(&app_h, true);
    });
}

#[tauri::command]
fn undo_last_dictation(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    let hwnd = state.last_dictation_hwnd.lock().ok().and_then(|g| *g);
    let _ = send_ctrl_z_to_window(hwnd);
    if let Some(w) = app.get_webview_window("listening") {
        let _ = w.close();
    }
}

#[tauri::command]
fn stop_dictation(state: tauri::State<'_, AppState>) {
    if let Ok(mut tx_opt) = state.dictation_stop_tx.lock()
        && let Some(tx) = tx_opt.take()
    {
        let _ = tx.send(());
    }
}

#[tauri::command]
fn cancel_dictation(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    state.dictation_cancel.store(true, Ordering::Relaxed);
    if let Ok(mut tx_opt) = state.dictation_stop_tx.lock()
        && let Some(tx) = tx_opt.take()
    {
        let _ = tx.send(());
    }
    if let Some(w) = app.get_webview_window("listening") {
        let _ = w.close();
    }
    let _ = app.emit_to("mascot", "mascot:listening", false);
}

fn build_settings_snapshot(cfg: &AppConfig) -> SettingsSnapshot {
    SettingsSnapshot {
        active_provider: cfg.active_provider.clone(),
        gemini_model: cfg.gemini_model.clone(),
        has_gemini_key: has_api_key("gemini"),
        dictate_hotkey: cfg.dictate_hotkey.clone(),
        ask_hotkey: cfg.ask_hotkey.clone(),
        do_hotkey: cfg.do_hotkey.clone(),
        capture_hotkey: cfg.capture_hotkey.clone(),
        toggle_hotkey: cfg.toggle_hotkey.clone(),
        dock_edge: cfg.dock_edge,
        app_allow_list: cfg.app_allow_list.clone(),
        theme: cfg.theme.clone(),
        typing_delay_ms: cfg.typing_delay_ms,
        accurate_dictation_mode: cfg.accurate_dictation_mode,
        wake_word_enabled: cfg.wake_word_enabled,
        mic_device_id: cfg.mic_device_id.clone(),
        auto_update: cfg.auto_update,
        auto_speak_responses: cfg.auto_speak_responses,
        kokoro_voice: cfg.kokoro_voice.clone(),
        appear_ms: cfg.appear_ms,
        disappear_ms: cfg.disappear_ms,
        result_stay_secs: cfg.result_stay_secs,
        answer_stay_secs: cfg.answer_stay_secs,
        menu_stay_secs: cfg.menu_stay_secs,
        conflicts: shortcut_conflicts(cfg),
    }
}

fn register_all_shortcuts(app: &tauri::AppHandle, cfg: &AppConfig) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    for chord in [
        cfg.toggle_hotkey.as_str(),
        cfg.dictate_hotkey.as_str(),
        cfg.ask_hotkey.as_str(),
        cfg.do_hotkey.as_str(),
        cfg.capture_hotkey.as_str(),
    ] {
        let trimmed = chord.trim();
        if !trimmed.is_empty() {
            let _ = gs.register(trimmed);
        }
    }
}

#[tauri::command]
async fn open_settings(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = open_settings_window(&app);
    });
    Ok(())
}

#[tauri::command]
fn settings_ready(state: tauri::State<'_, AppState>) -> Result<SettingsSnapshot, String> {
    if let Ok(mut t) = state.settings_last_activity.lock() {
        *t = Instant::now();
    }
    let cfg = state
        .config
        .lock()
        .map(|g| g.clone())
        .map_err(|_| "config lock poisoned")?;
    Ok(build_settings_snapshot(&cfg))
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    payload: SaveSettingsPayload,
) -> Result<SettingsSnapshot, String> {
    let updated = {
        let mut guard = state.config.lock().map_err(|_| "config lock poisoned")?;
        guard.active_provider = payload.active_provider;
        guard.gemini_model = payload.gemini_model;
        guard.dictate_hotkey = payload.dictate_hotkey;
        guard.ask_hotkey = payload.ask_hotkey;
        guard.do_hotkey = payload.do_hotkey;
        guard.capture_hotkey = payload.capture_hotkey;
        guard.toggle_hotkey = payload.toggle_hotkey;
        guard.dock_edge = payload.dock_edge;
        guard.app_allow_list = payload.app_allow_list;
        guard.theme = payload.theme;
        guard.typing_delay_ms = payload.typing_delay_ms;
        guard.accurate_dictation_mode = payload.accurate_dictation_mode;
        guard.wake_word_enabled = payload.wake_word_enabled;
        guard.mic_device_id = payload.mic_device_id;
        guard.auto_update = payload.auto_update;
        guard.auto_speak_responses = payload.auto_speak_responses;
        guard.kokoro_voice = payload.kokoro_voice;
        guard.appear_ms = payload.appear_ms;
        guard.disappear_ms = payload.disappear_ms;
        guard.result_stay_secs = payload.result_stay_secs;
        guard.answer_stay_secs = payload.answer_stay_secs;
        guard.menu_stay_secs = payload.menu_stay_secs;
        *guard = guard.clone().sanitized();
        guard.clone()
    };
    if let Ok(mut t) = state.settings_last_activity.lock() {
        *t = Instant::now();
    }
    if let Ok(mut p) = state.panel.lock() {
        p.provider = LlmProvider::from_str_lossy(&updated.active_provider);
    }
    save_config_to(&config_path(), &updated).map_err(|e| e.to_string())?;
    position_mascot(&app, &updated);
    position_panel(&app, &updated);
    let _ = app.emit_to("mascot", "mascot:dock-edge", updated.dock_edge);
    register_all_shortcuts(&app, &updated);
    if updated.wake_word_enabled {
        spawn_wake_word_loop(app.clone());
    } else {
        state.wake_word_running.store(false, Ordering::Relaxed);
        let _ = app.emit_to("mascot", "mascot:wake-armed", false);
    }
    Ok(build_settings_snapshot(&updated))
}

#[tauri::command]
fn close_settings(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.close();
    }
}

fn notes_store_path() -> std::path::PathBuf {
    app_data_dir().join("notes").join("notes.json")
}

fn load_notes_from_disk() -> Vec<NoteEntry> {
    let path = notes_store_path();
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn write_notes_to_disk(notes: &[NoteEntry]) -> Result<(), String> {
    let path = notes_store_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(notes).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

#[tauri::command]
fn notes_bootstrap(state: tauri::State<'_, AppState>) -> NotesBootstrap {
    if let Ok(mut t) = state.notes_last_activity.lock() {
        *t = Instant::now();
    }
    let pending_text = state
        .notes_pending_text
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    NotesBootstrap {
        pending_text,
        notes: load_notes_from_disk(),
    }
}

#[tauri::command]
fn list_notes(state: tauri::State<'_, AppState>) -> Vec<NoteEntry> {
    if let Ok(mut t) = state.notes_last_activity.lock() {
        *t = Instant::now();
    }
    load_notes_from_disk()
}

#[tauri::command]
fn save_note(
    state: tauri::State<'_, AppState>,
    id: String,
    title: String,
    html: String,
) -> Result<Vec<NoteEntry>, String> {
    if let Ok(mut t) = state.notes_last_activity.lock() {
        *t = Instant::now();
    }
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut notes = load_notes_from_disk();
    if let Some(existing) = notes.iter_mut().find(|n| n.id == id) {
        existing.title = title;
        existing.html = html;
        existing.updated_at = now_secs;
    } else {
        notes.push(NoteEntry {
            id,
            title,
            html,
            updated_at: now_secs,
        });
    }
    notes.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    notes.truncate(50);
    write_notes_to_disk(&notes)?;
    Ok(notes)
}

#[tauri::command]
fn close_notes(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("notes") {
        let _ = w.close();
    }
}

async fn speak_text_internal(app: &tauri::AppHandle, text: String) -> Result<(), String> {
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Ok(());
    }
    let state = app.state::<AppState>();
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    if cfg.muted {
        return Ok(());
    }
    state.tts_cancel.store(false, Ordering::Relaxed);

    let mdir = models_dir();
    let kp = kokoro_model_path(&mdir);
    let vp = kokoro_voice_path(&mdir, &cfg.kokoro_voice);
    let voice_url = format!("{KOKORO_VOICE_BASE_URL}/{}.bin", cfg.kokoro_voice);
    ensure_onnxruntime_dll(&mdir)
        .await
        .map_err(|e| e.to_string())?;
    download_file_if_missing(KOKORO_MODEL_URL, &kp)
        .await
        .map_err(|e| e.to_string())?;
    download_file_if_missing(&voice_url, &vp)
        .await
        .map_err(|e| e.to_string())?;

    let kokoro_arc = state.kokoro_engine.clone();
    let last_used_arc = state.kokoro_last_used.clone();
    let cancel_flag = state.tts_cancel.clone();
    let voice_name = cfg.kokoro_voice.clone();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let sentences = split_sentences_for_tts(&trimmed);
        for sentence in sentences {
            if cancel_flag.load(Ordering::Relaxed) {
                break;
            }
            let pcm = {
                let mut guard = kokoro_arc
                    .lock()
                    .map_err(|_| "kokoro lock poisoned".to_string())?;
                if guard.is_none() {
                    let eng = KokoroTtsEngine::load(&mdir, &voice_name).map_err(|e| e.to_string())?;
                    *guard = Some(eng);
                }
                if let Ok(mut ts) = last_used_arc.lock() {
                    *ts = Instant::now();
                }
                let eng = guard.as_mut().expect("kokoro engine initialized");
                eng.synthesize_sentence(&sentence, 1.0)
                    .map_err(|e| e.to_string())?
            };
            play_pcm_24k_mono(&pcm, &cancel_flag).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn speak_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    speak_text_internal(&app, text).await
}

#[tauri::command]
fn stop_speaking(state: tauri::State<'_, AppState>) {
    state.tts_cancel.store(true, Ordering::Relaxed);
}

#[derive(Debug, Clone, Serialize)]
struct ModelDownloadProgress {
    label: String,
    downloaded: u64,
    total: Option<u64>,
    step: usize,
    total_steps: usize,
}

#[tauri::command]
async fn download_local_models(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let voice = state
        .config
        .lock()
        .map(|g| g.kokoro_voice.clone())
        .unwrap_or_else(|_| "af_heart".to_string());
    let mdir = models_dir();
    let voice_url = format!("{KOKORO_VOICE_BASE_URL}/{voice}.bin");
    let targets = [
        ("Whisper Base EN", WHISPER_BASE_EN_URL.to_string(), whisper_model_path(&mdir)),
        ("Kokoro-82M INT8", KOKORO_MODEL_URL.to_string(), kokoro_model_path(&mdir)),
        (
            "Kokoro Voice",
            voice_url,
            kokoro_voice_path(&mdir, &voice),
        ),
    ];
    let total_steps = targets.len();
    for (idx, (label, url, dest)) in targets.iter().enumerate() {
        let app_h = app.clone();
        let lbl = (*label).to_string();
        download_file_with_progress(url, dest, move |downloaded, total| {
            let _ = app_h.emit_to(
                "settings",
                "models:download-progress",
                ModelDownloadProgress {
                    label: lbl.clone(),
                    downloaded,
                    total,
                    step: idx + 1,
                    total_steps,
                },
            );
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    let _ = ensure_onnxruntime_dll(&mdir).await;
    let _ = mdir.join(ONNXRUNTIME_DLL_FILE);
    Ok(())
}

#[tauri::command]
fn get_model_packs(state: tauri::State<'_, AppState>) -> Vec<ModelPackStatus> {
    let voice = state
        .config
        .lock()
        .map(|g| g.kokoro_voice.clone())
        .unwrap_or_else(|_| "af_heart".to_string());
    list_model_packs(&models_dir(), &voice)
}

#[tauri::command]
async fn download_model_pack(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<Vec<ModelPackStatus>, String> {
    let voice = state
        .config
        .lock()
        .map(|g| g.kokoro_voice.clone())
        .unwrap_or_else(|_| "af_heart".to_string());
    let mdir = models_dir();
    match id.as_str() {
        "streaming" => {
            let sdir = streaming_stt_dir(&mdir);
            let files = [
                STREAMING_ENCODER_FILE,
                STREAMING_DECODER_FILE,
                STREAMING_JOINER_FILE,
                STREAMING_TOKENS_FILE,
            ];
            for (idx, file) in files.iter().enumerate() {
                let app_h = app.clone();
                let lbl = format!("Zipformer ({file})");
                let url = format!("{STREAMING_STT_BASE_URL}/{file}");
                download_file_with_progress(&url, &sdir.join(file), move |downloaded, total| {
                    let _ = app_h.emit_to(
                        "settings",
                        "models:download-progress",
                        ModelDownloadProgress {
                            label: lbl.clone(),
                            downloaded,
                            total,
                            step: idx + 1,
                            total_steps: files.len(),
                        },
                    );
                })
                .await
                .map_err(|e| e.to_string())?;
            }
        }
        "parakeet" => {
            let app_h = app.clone();
            ensure_parakeet_models_with_progress(&mdir, move |downloaded, total| {
                let _ = app_h.emit_to(
                    "settings",
                    "models:download-progress",
                    ModelDownloadProgress {
                        label: "Parakeet TDT 0.6B v3".to_string(),
                        downloaded,
                        total,
                        step: 1,
                        total_steps: 1,
                    },
                );
            })
            .await
            .map_err(|e| e.to_string())?;
        }
        "kokoro" => {
            let app_h = app.clone();
            ensure_onnxruntime_dll_with_progress(&mdir, move |downloaded, total| {
                let _ = app_h.emit_to(
                    "settings",
                    "models:download-progress",
                    ModelDownloadProgress {
                        label: "ONNX Runtime DLL".to_string(),
                        downloaded,
                        total,
                        step: 1,
                        total_steps: 3,
                    },
                );
            })
            .await
            .map_err(|e| e.to_string())?;
            let voice_url = format!("{KOKORO_VOICE_BASE_URL}/{voice}.bin");
            let targets = [
                ("Kokoro-82M INT8", KOKORO_MODEL_URL.to_string(), kokoro_model_path(&mdir)),
                ("Kokoro Voice", voice_url, kokoro_voice_path(&mdir, &voice)),
            ];
            for (idx, (label, url, dest)) in targets.iter().enumerate() {
                let app_h = app.clone();
                let lbl = (*label).to_string();
                download_file_with_progress(url, dest, move |downloaded, total| {
                    let _ = app_h.emit_to(
                        "settings",
                        "models:download-progress",
                        ModelDownloadProgress {
                            label: lbl.clone(),
                            downloaded,
                            total,
                            step: idx + 2,
                            total_steps: 3,
                        },
                    );
                })
                .await
                .map_err(|e| e.to_string())?;
            }
        }
        "kws" => {
            let app_h = app.clone();
            ensure_kws_models_with_progress(&mdir, move |downloaded, total| {
                let _ = app_h.emit_to(
                    "settings",
                    "models:download-progress",
                    ModelDownloadProgress {
                        label: "Wake Word (KWS 3.3M)".to_string(),
                        downloaded,
                        total,
                        step: 1,
                        total_steps: 1,
                    },
                );
            })
            .await
            .map_err(|e| e.to_string())?;
        }
        other => return Err(format!("Unknown model pack: {other}")),
    }
    Ok(list_model_packs(&mdir, &voice))
}

#[tauri::command]
fn delete_model_pack_cmd(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<Vec<ModelPackStatus>, String> {
    if id == "streaming"
        && let Ok(mut g) = state.streaming_stt_engine.lock()
    {
        *g = None;
    } else if id == "parakeet"
        && let Ok(mut g) = state.parakeet_engine.lock()
    {
        *g = None;
    } else if id == "kokoro"
        && let Ok(mut g) = state.kokoro_engine.lock()
    {
        *g = None;
    }
    let voice = state
        .config
        .lock()
        .map(|g| g.kokoro_voice.clone())
        .unwrap_or_else(|_| "af_heart".to_string());
    let mdir = models_dir();
    delete_model_pack(&mdir, &id, &voice).map_err(|e| e.to_string())?;
    Ok(list_model_packs(&mdir, &voice))
}

#[tauri::command]
fn list_installed_apps() -> Vec<InstalledApp> {
    index_installed_apps()
}

fn open_app_internal(app: &tauri::AppHandle, query: &str) -> Result<OpenAppOutcome, String> {
    let q = query.trim().to_ascii_lowercase();
    if q == "new note" || q == "note" || q == "notes" || q == "open notes" || q == "pokey notes" {
        open_notes_with_text(app, None)?;
        return Ok(OpenAppOutcome::Launched {
            name: "Pokey Notes".to_string(),
            target: "notes".to_string(),
        });
    }
    let res = open_app_by_name(query).map_err(|e| e.to_string())?;
    match &res {
        OpenAppOutcome::FocusedExisting { .. } | OpenAppOutcome::Launched { .. } => {
            let _ = app.emit_to("mascot", "mascot:state", "success");
            let app_h = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                let _ = app_h.emit_to("mascot", "mascot:state", "idle");
            });
        }
        _ => {}
    }
    Ok(res)
}

#[tauri::command]
fn open_app(app: tauri::AppHandle, query: String) -> Result<OpenAppOutcome, String> {
    open_app_internal(&app, &query)
}

fn open_confirm_close_window(app: &tauri::AppHandle, proc_name: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Ok(mut slot) = state.pending_close_app.lock() {
        *slot = Some(proc_name);
    }
    if let Some(w) = app.get_webview_window("confirm") {
        let _ = w.show();
        apply_no_activate_window(&w);
        return Ok(());
    }
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let work = primary_work_area();
    let mas = mascot_window_bounds(
        &work,
        cfg.dock_edge,
        cfg.vertical_ratio,
        MASCOT_LOGICAL_W,
        MASCOT_LOGICAL_H,
    );
    let rect = panel_window_bounds(&work, &mas, cfg.dock_edge, 310, 218);
    let scale = work.dpi.max(96) as f64 / 96.0;
    let win = WebviewWindowBuilder::new(app, "confirm", WebviewUrl::App("confirm.html".into()))
        .title("Confirm Close")
        .inner_size(310.0, 218.0)
        .position(rect.x as f64 / scale, rect.y as f64 / scale)
        .visible(true)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .resizable(false)
        .build()
        .map_err(|e| e.to_string())?;
    apply_no_activate_window(&win);
    Ok(())
}

fn request_close_app_internal(
    app: &tauri::AppHandle,
    query: &str,
    voice_triggered: bool,
) -> Result<String, String> {
    let matches = resolve_close_target(query).map_err(|e| e.to_string())?;
    let proc_name = matches[0].process_name.clone();
    let proc_lower = proc_name.to_ascii_lowercase();
    let state = app.state::<AppState>();
    let always_allowed = state
        .config
        .lock()
        .map(|c| {
            c.auto_close_allowed_apps
                .iter()
                .any(|a| a == &proc_lower || a == proc_lower.strip_suffix(".exe").unwrap_or(&proc_lower))
        })
        .unwrap_or(false);

    if voice_triggered && !always_allowed {
        open_confirm_close_window(app, proc_name.clone())?;
        return Ok(format!("confirm_required:{proc_name}"));
    }

    let closed = close_app_graceful(&proc_name).map_err(|e| e.to_string())?;
    let _ = app.emit_to("mascot", "mascot:state", "success");
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let _ = app_h.emit_to("mascot", "mascot:state", "idle");
    });
    Ok(format!(
        "Closed {} ({} window(s))",
        closed.process_name, closed.windows_signaled
    ))
}

#[tauri::command]
fn request_close_app(
    app: tauri::AppHandle,
    query: String,
    voice_triggered: bool,
) -> Result<String, String> {
    request_close_app_internal(&app, &query, voice_triggered)
}

#[tauri::command]
fn confirm_ready(state: tauri::State<'_, AppState>) -> Option<ConfirmCloseInfo> {
    state
        .pending_close_app
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .map(|app_name| ConfirmCloseInfo { app_name })
}

#[tauri::command]
fn confirm_close_app(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    always_allow: bool,
) -> Result<String, String> {
    if let Some(w) = app.get_webview_window("confirm") {
        let _ = w.close();
    }
    let target = state
        .pending_close_app
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .ok_or_else(|| "no pending close target".to_string())?;

    if always_allow
        && let Ok(mut guard) = state.config.lock()
    {
        let lower = target.to_ascii_lowercase();
        if !guard.auto_close_allowed_apps.contains(&lower) {
            guard.auto_close_allowed_apps.push(lower);
        }
        *guard = guard.clone().sanitized();
        let _ = save_config_to(&config_path(), &guard);
    }

    let closed = close_app_graceful(&target).map_err(|e| e.to_string())?;
    let _ = app.emit_to("mascot", "mascot:state", "success");
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let _ = app_h.emit_to("mascot", "mascot:state", "idle");
    });
    Ok(format!(
        "Closed {} ({} window(s))",
        closed.process_name, closed.windows_signaled
    ))
}

#[tauri::command]
fn cancel_close_app(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    if let Ok(mut g) = state.pending_close_app.lock() {
        *g = None;
    }
    if let Some(w) = app.get_webview_window("confirm") {
        let _ = w.close();
    }
}

async fn execute_do_command_internal(
    app: &tauri::AppHandle,
    command: String,
    voice_triggered: bool,
) -> Result<String, String> {
    let trimmed = command.trim().to_string();
    if trimmed.is_empty() {
        return Err("command cannot be empty".into());
    }
    let state = app.state::<AppState>();
    let target = state.captured_target.lock().ok().and_then(|g| g.clone());
    let delay_ms = state.config.lock().map(|c| c.typing_delay_ms).unwrap_or(18);
    let transport = state.transport.clone();
    let api_key = get_api_key("gemini")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let app_hints: Vec<String> = index_installed_apps()
        .into_iter()
        .map(|a| a.name)
        .collect();
    let open_windows = list_running_app_windows();
    let open_window_hints: Vec<String> = open_windows
        .iter()
        .map(|w| format!("{}: {}", w.process_name, w.title))
        .collect();

    let (_tx, rx) = watch::channel(false);
    let _ = app.emit_to("mascot", "mascot:state", "thinking");
    let call = match ai_run_do_command(
        &transport,
        &api_key,
        &trimmed,
        &app_hints,
        &open_window_hints,
        rx,
    )
    .await
    {
        Ok(c) => c,
        Err(e) => {
            let _ = app.emit_to("mascot", "mascot:state", "error");
            return Err(e.to_string());
        }
    };

    let outcome = match call {
        AgentToolCall::AppOpen { name } => match open_app_internal(app, &name)? {
            OpenAppOutcome::FocusedExisting { name } => format!("Focused {name}"),
            OpenAppOutcome::Launched { name, .. } => format!("Opened {name}"),
            OpenAppOutcome::Ambiguous { candidates } => {
                format!("Multiple matches found: {}", candidates.join(", "))
            }
            OpenAppOutcome::NotFound { query } => format!("Could not find app '{query}'"),
        },
        AgentToolCall::AppClose { name } => {
            request_close_app_internal(app, &name, voice_triggered)?
        }
        AgentToolCall::FocusWindow { query } => match focus_window_by_query(&query) {
            Some(w) => format!("Focused {} ({})", w.title, w.process_name),
            None => format!("No open window matching '{query}'"),
        },
        AgentToolCall::ListWindows => {
            let count = open_windows.len();
            if count == 0 {
                "No other application windows are currently open.".to_string()
            } else {
                let sample: Vec<String> = open_windows
                    .iter()
                    .take(8)
                    .map(|w| w.title.clone())
                    .collect();
                format!("You have {count} windows open: {}", sample.join(", "))
            }
        }
        AgentToolCall::OpenFolder { target } => {
            let opened = open_folder_target(&target).map_err(|e| e.to_string())?;
            format!("Opened folder {opened}")
        }
        AgentToolCall::FindFiles { query, folder } => {
            let hits = tokio::task::spawn_blocking(move || {
                fast_find_files(&query, folder.as_deref())
            })
            .await
            .map_err(|e| e.to_string())?;
            if hits.is_empty() {
                "No matching files or folders found.".to_string()
            } else {
                format!("Found {} match(es):\n{}", hits.len(), hits.join("\n"))
            }
        }
        AgentToolCall::RunTerminal { command } => {
            let lower = command.to_ascii_lowercase();
            let blocked = [
                "format ",
                "diskpart",
                "bcdedit",
                "shutdown",
                "restart-computer",
                "stop-computer",
                "rm -rf c:\\",
                "rd /s /q c:\\",
                "del /f /s /q c:\\",
            ];
            if blocked.iter().any(|b| lower.contains(b)) {
                return Err("Blocked potentially destructive system command.".into());
            }
            let cmd_owned = command.clone();
            tokio::task::spawn_blocking(move || -> Result<String, String> {
                let mut c = std::process::Command::new("powershell");
                c.args(["-NoProfile", "-Command", &cmd_owned]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(0x0800_0000);
                }
                let output = c.output().map_err(|e| format!("Terminal failed: {e}"))?;
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if output.status.success() {
                    if stdout.is_empty() {
                        Ok("Command completed.".to_string())
                    } else {
                        Ok(stdout.chars().take(600).collect())
                    }
                } else {
                    Err(if stderr.is_empty() {
                        format!("Command exited with {}", output.status)
                    } else {
                        stderr.chars().take(400).collect()
                    })
                }
            })
            .await
            .map_err(|e| e.to_string())??
        }
        AgentToolCall::CopyToClipboard { text } => {
            app.clipboard()
                .write_text(text)
                .map_err(|e| format!("Clipboard failed: {e}"))?;
            "Copied to clipboard.".to_string()
        }
        AgentToolCall::StartDictation => {
            trigger_dictate(app, true);
            "Started live dictation.".to_string()
        }
        AgentToolCall::ComposeWrite { text } => match target {
            Some(t) if t.focus_kind == FocusKind::Password => {
                let _ = app.emit_to("mascot", "mascot:state", "error");
                return Err("Refusing to write into a password field.".into());
            }
            Some(t) if matches!(t.focus_kind, FocusKind::Editable | FocusKind::Uncertain) => {
                if !is_target_still_valid(t.hwnd) {
                    return Err("Target window closed before writing draft.".into());
                }
                let cancel_flag = state.typing_cancel.clone();
                cancel_flag.store(false, Ordering::Relaxed);
                let hwnd = t.hwnd;
                tokio::task::spawn_blocking(move || {
                    type_into_window_with_delay(Some(hwnd), &text, delay_ms, &cancel_flag, |_, _| {})
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
                "Typed draft into focused field (not sent).".to_string()
            }
            _ => {
                open_notes_with_text(app, Some(text))?;
                "Opened Pokey Notes with draft.".to_string()
            }
        },
        AgentToolCall::OpenUrl { url } => {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err("Refusing non-http(s) URL.".into());
            }
            open_url_in_browser(&url)?;
            format!("Opened {url}")
        }
        AgentToolCall::WebSearch { query } => {
            let encoded: String = query
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    b' ' => "+".to_string(),
                    other => format!("%{other:02X}"),
                })
                .collect();
            let search_url = format!("https://www.google.com/search?q={encoded}");
            open_url_in_browser(&search_url)?;
            format!("Searching Google for '{query}'")
        }
        AgentToolCall::Reply { text } => text,
    };

    let (should_speak, is_muted) = state
        .config
        .lock()
        .map(|c| (c.auto_speak_responses, c.muted))
        .unwrap_or((false, false));
    if !is_muted && (voice_triggered || should_speak) {
        let app_s = app.clone();
        let say = outcome.clone();
        tauri::async_runtime::spawn(async move {
            let _ = speak_text_internal(&app_s, say).await;
        });
    }

    let _ = app.emit_to("mascot", "mascot:state", "success");
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let _ = app_h.emit_to("mascot", "mascot:state", "idle");
    });
    Ok(outcome)
}

fn open_url_in_browser(url: &str) -> Result<(), String> {
    let mut cmd = std::process::Command::new("rundll32");
    cmd.args(["url.dll,FileProtocolHandler", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open URL: {e}"))
}

#[tauri::command]
async fn transcribe_audio_snippet(
    app: tauri::AppHandle,
    mut samples: Vec<f32>,
) -> Result<String, String> {
    for s in &mut samples {
        if !s.is_finite() {
            *s = 0.0;
        }
    }
    let trimmed: Vec<f32> = trim_silence_vad(&samples, 0.008).to_vec();
    if trimmed.len() < 400 {
        return Ok(String::new());
    }
    let state = app.state::<AppState>();
    let mdir = models_dir();
    let use_parakeet = state
        .config
        .lock()
        .map(|c| c.accurate_dictation_mode)
        .unwrap_or(false)
        && parakeet_is_installed(&mdir);

    if use_parakeet {
        let pdir = mini_jarvis_ai::local_models::parakeet_model_dir(&mdir);
        let arc = state.parakeet_engine.clone();
        return tokio::task::spawn_blocking(move || -> Result<String, String> {
            let mut g = arc.lock().map_err(|_| "parakeet lock poisoned".to_string())?;
            if g.is_none() {
                *g = Some(ParakeetOfflineEngine::load(&pdir).map_err(|e| e.to_string())?);
            }
            let eng = g.as_ref().ok_or_else(|| "parakeet engine missing".to_string())?;
            eng.transcribe_16k(&trimmed).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?;
    }

    let sdir = ensure_streaming_stt_models(&mdir)
        .await
        .map_err(|e| e.to_string())?;
    let arc = state.streaming_stt_engine.clone();
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let mut g = arc.lock().map_err(|_| "stt lock poisoned".to_string())?;
        if g.is_none() {
            *g = Some(StreamingSttEngine::load(&sdir).map_err(|e| e.to_string())?);
        }
        let eng = g.as_ref().ok_or_else(|| "stt engine missing".to_string())?;
        let stream = eng.create_stream();
        let _ = eng.decode_chunk(&stream, &trimmed);
        Ok(eng.finish_stream(&stream).trim().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn boost_quiet_mic(chunk: &mut [f32]) {
    let peak = chunk.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    if peak > 0.0005 && peak < 0.08 {
        let gain = (0.12 / peak).clamp(1.0, 8.0);
        for s in chunk {
            *s = (*s * gain).clamp(-1.0, 1.0);
        }
    }
}

#[tauri::command]
async fn execute_do_command(
    app: tauri::AppHandle,
    command: String,
    voice_triggered: Option<bool>,
) -> Result<String, String> {
    execute_do_command_internal(&app, command, voice_triggered.unwrap_or(false)).await
}

fn spawn_wake_word_loop(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    if state
        .wake_word_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }

    tauri::async_runtime::spawn(async move {
        let kws_dir = match ensure_kws_models(&models_dir()).await {
            Ok(d) => d,
            Err(e) => {
                app.state::<AppState>()
                    .wake_word_running
                    .store(false, Ordering::Relaxed);
                let _ = app.emit_to("mascot", "mascot:wake-armed", false);
                show_notice_toast(&app, "Hey Pokey model download failed", &e.to_string());
                return;
            }
        };
        let kws = match tokio::task::spawn_blocking(move || WakeWordEngine::load(&kws_dir)).await {
            Ok(Ok(engine)) => engine,
            Ok(Err(e)) => {
                app.state::<AppState>()
                    .wake_word_running
                    .store(false, Ordering::Relaxed);
                let _ = app.emit_to("mascot", "mascot:wake-armed", false);
                show_notice_toast(&app, "Hey Pokey unavailable", &e.to_string());
                return;
            }
            Err(e) => {
                app.state::<AppState>()
                    .wake_word_running
                    .store(false, Ordering::Relaxed);
                let _ = app.emit_to("mascot", "mascot:wake-armed", false);
                show_notice_toast(&app, "Hey Pokey error", &e.to_string());
                return;
            }
        };

        let _ = app.emit_to("mascot", "mascot:wake-armed", true);

        loop {
            let state = app.state::<AppState>();
            let enabled = state
                .config
                .lock()
                .map(|c| c.wake_word_enabled)
                .unwrap_or(false);
            if !enabled || !state.wake_word_running.load(Ordering::Relaxed) {
                break;
            }
            if state.dictation_active.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }

            let Ok(recorder) = MicRecorder::start() else {
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            };
            let stream = kws.create_stream();
            let mut woke = false;

            while state.wake_word_running.load(Ordering::Relaxed)
                && !state.dictation_active.load(Ordering::Relaxed)
            {
                let still_enabled = state
                    .config
                    .lock()
                    .map(|c| c.wake_word_enabled)
                    .unwrap_or(false);
                if !still_enabled {
                    break;
                }
                let mut chunk = recorder.take_new_16k_mono();
                if !chunk.is_empty() {
                    boost_quiet_mic(&mut chunk);
                    if kws.check_chunk(&stream, &chunk) {
                        woke = true;
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }

            if !woke {
                drop(recorder);
                continue;
            }

            // Capture foreground target before showing any UI (`RULE 5`).
            let _ = capture_target_now(&app);
            let _ = app.emit_to("mascot", "mascot:listening", true);

            if let Ok(model_dir) = ensure_streaming_stt_models(&models_dir()).await {
                let stt_arc = state.streaming_stt_engine.clone();
                let loaded = tokio::task::spawn_blocking(move || -> bool {
                    let Ok(mut g) = stt_arc.lock() else {
                        return false;
                    };
                    if g.is_none()
                        && let Ok(eng) = StreamingSttEngine::load(&model_dir)
                    {
                        *g = Some(eng);
                    }
                    g.is_some()
                })
                .await
                .unwrap_or(false);

                if loaded {
                    let stt_stream_opt = state
                        .streaming_stt_engine
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|e| e.create_stream()));
                    if let Some(stt_stream) = stt_stream_opt {
                        let deadline = Instant::now() + Duration::from_secs(6);
                        let mut cmd_text = String::new();
                        while Instant::now() < deadline {
                            let chunk = recorder.take_new_16k_mono();
                            if !chunk.is_empty()
                                && let Ok(g) = state.streaming_stt_engine.lock()
                                && let Some(eng) = g.as_ref()
                            {
                                let (txt, endp) = eng.decode_chunk(&stt_stream, &chunk);
                                if !txt.is_empty() {
                                    cmd_text = txt;
                                }
                                if endp && !cmd_text.trim().is_empty() {
                                    break;
                                }
                            }
                            tokio::time::sleep(Duration::from_millis(80)).await;
                        }
                        drop(recorder);
                        let _ = app.emit_to("mascot", "mascot:listening", false);
                        if !cmd_text.trim().is_empty() {
                            let lower_cmd = cmd_text.trim().to_ascii_lowercase();
                            if matches!(
                                lower_cmd.as_str(),
                                "write" | "dictate" | "start writing" | "start dictation" | "type"
                            ) {
                                trigger_dictate(&app, true);
                            } else {
                                match execute_do_command_internal(&app, cmd_text, true).await {
                                    Ok(msg) => show_notice_toast(&app, "Pokey", &msg),
                                    Err(err) => show_notice_toast(&app, "Pokey error", &err),
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            drop(recorder);
            let _ = app.emit_to("mascot", "mascot:listening", false);
        }

        let _ = app.emit_to("mascot", "mascot:wake-armed", false);
        app.state::<AppState>()
            .wake_word_running
            .store(false, Ordering::Relaxed);
    });
}

#[tauri::command]
fn do_ready(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    if let Ok(g) = state.last_do_placement.lock()
        && let Some(pl) = *g
    {
        let _ = app.emit_to("do", "do:placement", pl);
    }
    if let Some(win) = app.get_webview_window("do") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[derive(Debug, Clone, Serialize)]
struct UpdateCheckResult {
    update_available: bool,
    current_size: u64,
    remote_size: u64,
    published_at: String,
    download_url: String,
}

async fn fetch_latest_release_info() -> Result<UpdateCheckResult, String> {
    let asset = fetch_github_release_asset("usernamezain/Mini-Jarvis", "dev-latest", "mini-jarvis.exe")
        .await
        .map_err(|e| e.to_string())?;
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let current_size = std::fs::metadata(&current_exe).map(|m| m.len()).unwrap_or(0);
    Ok(UpdateCheckResult {
        update_available: current_size != 0 && asset.size != current_size,
        current_size,
        remote_size: asset.size,
        published_at: asset.updated_at,
        download_url: asset.download_url,
    })
}

#[tauri::command]
async fn check_for_update() -> Result<UpdateCheckResult, String> {
    fetch_latest_release_info().await
}

#[tauri::command]
async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    let info = fetch_latest_release_info().await?;
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let update_dir = app_data_dir().join("update");
    std::fs::create_dir_all(&update_dir).map_err(|e| e.to_string())?;
    let staged = update_dir.join("mini-jarvis.new.exe");
    let _ = std::fs::remove_file(&staged);

    download_file_with_progress(&info.download_url, &staged, |downloaded, total| {
        let _ = app.emit_to(
            "settings",
            "models:download-progress",
            ModelDownloadProgress {
                label: "Pokey Update".to_string(),
                downloaded,
                total,
                step: 1,
                total_steps: 1,
            },
        );
    })
    .await
    .map_err(|e| e.to_string())?;

    let pid = std::process::id();
    let ps1 = update_dir.join("apply_update.ps1");
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 350; Move-Item -Force -Path '{}' -Destination '{}'; Start-Process -FilePath '{}'",
        staged.display().to_string().replace('\'', "''"),
        current_exe.display().to_string().replace('\'', "''"),
        current_exe.display().to_string().replace('\'', "''"),
    );
    std::fs::write(&ps1, script).map_err(|e| e.to_string())?;
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&ps1)
        .spawn()
        .map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
struct PopupTimings {
    appear_ms: u64,
    disappear_ms: u64,
    result_stay_secs: f64,
    answer_stay_secs: f64,
    menu_stay_secs: f64,
}

#[tauri::command]
fn get_popup_timings(state: tauri::State<'_, AppState>) -> PopupTimings {
    let cfg = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    PopupTimings {
        appear_ms: cfg.appear_ms,
        disappear_ms: cfg.disappear_ms,
        result_stay_secs: cfg.result_stay_secs,
        answer_stay_secs: cfg.answer_stay_secs,
        menu_stay_secs: cfg.menu_stay_secs,
    }
}

#[tauri::command]
fn debug_list_windows(app: tauri::AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_iter()
        .map(|(lbl, w)| {
            let vis = w.is_visible().unwrap_or(false);
            let pos = w.outer_position().map(|p| format!("{},{}", p.x, p.y)).unwrap_or_default();
            format!("{lbl} visible={vis} pos=({pos})")
        })
        .collect()
}

#[tauri::command]
fn panel_ready(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> bool {
    if let Ok(g) = state.last_panel_placement.lock()
        && let Some(pl) = *g
    {
        let _ = app.emit_to("panel", "panel:placement", pl);
    }
    let non_act = state.panel_non_activating.load(Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("panel") {
        let _ = win.show();
        if !non_act {
            let _ = win.set_focus();
        }
    }
    let mut open_settings = false;
    if let Ok(mut p) = state.panel.lock() {
        p.touch();
        open_settings = p.open_settings_on_mount;
        p.open_settings_on_mount = false;
    }
    open_settings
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
    position_panel(&app, &updated);
    let _ = app.emit_to("mascot", "mascot:dock-edge", updated.dock_edge);
    Ok(())
}

#[tauri::command]
async fn toggle_panel(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        toggle_mascot_and_panel(&app);
    });
    Ok(())
}

#[tauri::command]
fn get_panel_state(state: tauri::State<'_, AppState>) -> Result<PanelSnapshot, String> {
    let cfg = state
        .config
        .lock()
        .map(|g| g.clone())
        .map_err(|_| "config lock poisoned")?;
    let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
    p.touch();
    Ok(PanelSnapshot {
        provider: p.provider,
        messages: p.messages.clone(),
        streaming: p.streaming,
        gemini_configured: has_api_key("gemini"),
        groq_configured: has_api_key("groq"),
        dock_edge: cfg.dock_edge,
        muted: cfg.muted,
        result: p.result.clone(),
    })
}

fn trigger_region_capture(app: &tauri::AppHandle) {
    if let Some(ov) = app.get_webview_window("overlay") {
        let _ = ov.close();
    }
    let Ok(screen) = capture_virtual_screen() else {
        return;
    };
    let Ok(bmp) = encode_bmp_bytes(&screen) else {
        return;
    };
    let (ox, oy, w, h) = (screen.origin_x, screen.origin_y, screen.width, screen.height);
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.captured_screen.lock() {
        *guard = Some(screen);
    }
    if let Ok(mut guard) = state.captured_bmp.lock() {
        *guard = Some(bmp);
    }

    if let Ok(win) = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay.html".into()))
        .title("Mini Jarvis Region")
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(true)
        .resizable(false)
        .build()
    {
        let _ = win.set_size(PhysicalSize::new(w, h));
        let _ = win.set_position(PhysicalPosition::new(ox, oy));
        let _ = win.set_focus();
        let _ = app.global_shortcut().register("Escape");
    }
}

#[tauri::command]
fn get_overlay_bounds(state: tauri::State<'_, AppState>) -> OverlayBounds {
    if let Ok(guard) = state.captured_screen.lock()
        && let Some(screen) = guard.as_ref()
    {
        return OverlayBounds {
            width: screen.width,
            height: screen.height,
        };
    }
    let s = mini_jarvis_os_control::primary_screen_size();
    OverlayBounds {
        width: s.width.max(1) as u32,
        height: s.height.max(1) as u32,
    }
}

#[tauri::command]
async fn cancel_region_capture(app: tauri::AppHandle) -> Result<(), String> {
    let _ = app.global_shortcut().unregister("Escape");
    tauri::async_runtime::spawn(async move {
        if let Some(ov) = app.get_webview_window("overlay") {
            let _ = ov.close();
        }
        let state = app.state::<AppState>();
        if let Ok(mut g) = state.captured_screen.lock() {
            *g = None;
        }
        if let Ok(mut g) = state.captured_bmp.lock() {
            *g = None;
        }
    });
    Ok(())
}

#[tauri::command]
fn clear_result_card(state: tauri::State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut p) = state.panel.lock() {
        p.result = None;
        p.touch();
    }
    Ok(())
}

#[tauri::command]
fn copy_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

#[tauri::command]
async fn type_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("nothing to type".into());
    }

    let state = app.state::<AppState>();
    let target = state
        .last_external_target
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let (hwnd, title) = match target {
        Some((h, t)) => (Some(h), if t.is_empty() { "focused app".to_string() } else { t }),
        None => (None, "focused app".to_string()),
    };

    state.typing_cancel.store(false, Ordering::Relaxed);
    let cancel_flag = state.typing_cancel.clone();

    let work = primary_work_area();
    let trect = toast_window_bounds(&work, 380, 128);
    let scale = work.dpi.max(96) as f64 / 96.0;
    if let Ok(toast_win) = WebviewWindowBuilder::new(&app, "toast", WebviewUrl::App("toast.html".into()))
        .title("Mini Jarvis Typing")
        .inner_size(380.0, 128.0)
        .position(trect.x as f64 / scale, trect.y as f64 / scale)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .resizable(false)
        .build()
    {
        let _ = toast_win.emit(
            "toast:progress",
            ToastProgress {
                target: title.clone(),
                preview: String::new(),
                pct: 0,
            },
        );
    }

    let text_owned = trimmed.to_string();
    let app_prog = app.clone();
    let title_prog = title.clone();
    let delay_ms = state
        .config
        .lock()
        .map(|g| g.typing_delay_ms)
        .unwrap_or(18);

    let res = tokio::task::spawn_blocking(move || {
        type_into_window_with_delay(hwnd, &text_owned, delay_ms, &cancel_flag, |done, total| {
            let pct = ((done * 100) / total.max(1)).min(100) as u8;
            let preview: String = text_owned.chars().take(done).collect();
            let _ = app_prog.emit_to(
                "toast",
                "toast:progress",
                ToastProgress {
                    target: title_prog.clone(),
                    preview,
                    pct,
                },
            );
        })
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Some(toast_win) = app.get_webview_window("toast") {
        let _ = toast_win.close();
    }

    res.map_err(|e| e.to_string())
}

#[tauri::command]
async fn submit_region_action(
    app: tauri::AppHandle,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    action: VisionAction,
    prompt: Option<String>,
) -> Result<(), String> {
    let (jpeg, anchor_rect) = {
        let state = app.state::<AppState>();
        let screen_opt = state
            .captured_screen
            .lock()
            .map_err(|_| "capture lock poisoned")?
            .take();
        if let Ok(mut bmp) = state.captured_bmp.lock() {
            *bmp = None;
        }
        let screen = screen_opt.ok_or_else(|| "no captured screen available".to_string())?;
        let anchor = PhysicalRect {
            x: screen.origin_x + x as i32,
            y: screen.origin_y + y as i32,
            width: w.max(1) as i32,
            height: h.max(1) as i32,
        };
        let bytes = crop_and_downscale_jpeg(&screen, x, y, w, h, 1280).map_err(|e| e.to_string())?;
        (bytes, anchor)
    };

    let action_label = match action {
        VisionAction::Ask => "ask",
        VisionAction::Translate => "translate",
        VisionAction::Calculate => "calculate",
        VisionAction::CopyText => "copy",
    }
    .to_string();

    let (provider, panel_state, transport, cancel_rx) = {
        let state = app.state::<AppState>();
        let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
        if let Some(tx) = p.cancel_tx.take() {
            let _ = tx.send(true);
        }
        let (tx, rx) = watch::channel(false);
        p.streaming = true;
        p.cancel_tx = Some(tx);
        p.touch();
        p.result = Some(ResultCardSnapshot {
            action: action_label.clone(),
            text: String::new(),
            streaming: true,
            error: None,
            error_message: None,
        });
        (
            p.provider,
            state.panel.clone(),
            state.transport.clone(),
            rx,
        )
    };

    let app_for_ui = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(ov) = app_for_ui.get_webview_window("overlay") {
            let _ = ov.close();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        let _ = open_popup_anchored(&app_for_ui, Some(anchor_rect), true);
        let _ = app_for_ui.emit_to("mascot", "mascot:state", "thinking");
        let _ = app_for_ui.emit_to(
            "panel",
            "panel:result-start",
            ResultStartPayload {
                action: action_label,
            },
        );

        let key = match get_api_key(provider.as_str()) {
            Ok(Some(k)) => k,
            Ok(None) => String::new(),
            Err(e) => {
                finish_result_error(&app_for_ui, &panel_state, AiErrorKind::InvalidKey, e.to_string());
                return;
            }
        };

        let res = stream_vision(
            &transport,
            provider,
            &key,
            &jpeg,
            action,
            prompt.as_deref(),
            cancel_rx,
            |delta| {
                if let Ok(mut p) = panel_state.lock() {
                    p.touch();
                    if let Some(r) = p.result.as_mut() {
                        r.text.push_str(delta);
                    }
                }
                let _ = app_for_ui.emit_to("panel", "panel:result-token", delta.to_string());
            },
        )
        .await;

        match res {
            Ok(_) => {
                if let Ok(mut p) = panel_state.lock() {
                    p.streaming = false;
                    p.cancel_tx = None;
                    p.touch();
                    if let Some(r) = p.result.as_mut() {
                        r.streaming = false;
                    }
                }
                let _ = app_for_ui.emit_to("panel", "panel:result-done", ());
                let _ = app_for_ui.emit_to("mascot", "mascot:state", "success");
                tokio::time::sleep(Duration::from_millis(1400)).await;
                let _ = app_for_ui.emit_to("mascot", "mascot:state", "idle");
            }
            Err(err) => {
                let _ = app_for_ui.emit_to("mascot", "mascot:state", "error");
                finish_result_error(&app_for_ui, &panel_state, err.kind(), err.to_string());
            }
        }
    });

    Ok(())
}

fn finish_result_error(
    app: &tauri::AppHandle,
    panel_state: &Arc<Mutex<PanelState>>,
    kind: AiErrorKind,
    message: String,
) {
    if let Ok(mut p) = panel_state.lock() {
        p.streaming = false;
        p.cancel_tx = None;
        p.touch();
        if let Some(r) = p.result.as_mut() {
            r.streaming = false;
            r.error = Some(kind);
            r.error_message = Some(message.clone());
        }
    }
    let _ = app.emit_to(
        "panel",
        "panel:result-error",
        ResultErrorPayload { kind, message },
    );
}

#[tauri::command]
fn set_provider(state: tauri::State<'_, AppState>, provider: LlmProvider) -> Result<(), String> {
    if let Ok(mut p) = state.panel.lock() {
        p.provider = provider;
        p.touch();
    }
    let updated = {
        let mut cfg = state.config.lock().map_err(|_| "config lock poisoned")?;
        cfg.active_provider = provider.as_str().to_string();
        cfg.clone()
    };
    save_config_to(&config_path(), &updated).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_api_key(
    state: tauri::State<'_, AppState>,
    provider: LlmProvider,
    key: String,
) -> Result<KeyStatus, String> {
    if let Ok(mut p) = state.panel.lock() {
        p.touch();
    }
    set_api_key(provider.as_str(), &key).map_err(|e| e.to_string())?;
    Ok(KeyStatus {
        gemini_configured: has_api_key("gemini"),
        groq_configured: has_api_key("groq"),
    })
}

#[tauri::command]
fn cancel_chat_stream(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
    p.touch();
    if let Some(tx) = p.cancel_tx.take() {
        let _ = tx.send(true);
    }
    Ok(())
}

#[tauri::command]
fn clear_chat(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
    p.touch();
    if let Some(tx) = p.cancel_tx.take() {
        let _ = tx.send(true);
    }
    p.streaming = false;
    p.messages.clear();
    Ok(())
}

#[tauri::command]
fn send_chat_message(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    text: String,
) -> Result<u64, String> {
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("message cannot be empty".into());
    }

    let (provider, assistant_id, turns, cancel_rx) = {
        let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
        if p.streaming {
            if let Some(tx) = p.cancel_tx.take() {
                let _ = tx.send(true);
            }
            p.streaming = false;
        }
        p.touch();
        let user_id = p.next_id;
        p.next_id += 1;
        p.messages.push(ChatMessage {
            id: user_id,
            role: ChatRole::User,
            text: trimmed,
            error: None,
            error_message: None,
        });

        let assistant_id = p.next_id;
        p.next_id += 1;
        p.messages.push(ChatMessage {
            id: assistant_id,
            role: ChatRole::Assistant,
            text: String::new(),
            error: None,
            error_message: None,
        });

        let turns: Vec<ChatTurn> = p
            .messages
            .iter()
            .filter(|m| m.id != assistant_id && m.error.is_none() && !m.text.is_empty())
            .map(|m| ChatTurn {
                role: m.role,
                text: m.text.clone(),
            })
            .collect();

        let (tx, rx) = watch::channel(false);
        p.streaming = true;
        p.cancel_tx = Some(tx);
        (p.provider, assistant_id, turns, rx)
    };

    spawn_stream_task(
        app,
        state.panel.clone(),
        state.transport.clone(),
        provider,
        assistant_id,
        turns,
        cancel_rx,
    );

    Ok(assistant_id)
}

#[tauri::command]
fn retry_last_message(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<u64, String> {
    let (provider, assistant_id, turns, cancel_rx) = {
        let mut p = state.panel.lock().map_err(|_| "panel lock poisoned")?;
        if p.streaming {
            if let Some(tx) = p.cancel_tx.take() {
                let _ = tx.send(true);
            }
            p.streaming = false;
        }
        p.touch();
        if let Some(last) = p.messages.last_mut()
            && last.role == ChatRole::Assistant
        {
            last.text.clear();
            last.error = None;
            last.error_message = None;
        }
        let assistant_id = if let Some(last) = p.messages.last()
            && last.role == ChatRole::Assistant
        {
            last.id
        } else {
            let id = p.next_id;
            p.next_id += 1;
            p.messages.push(ChatMessage {
                id,
                role: ChatRole::Assistant,
                text: String::new(),
                error: None,
                error_message: None,
            });
            id
        };

        let turns: Vec<ChatTurn> = p
            .messages
            .iter()
            .filter(|m| m.id != assistant_id && m.error.is_none() && !m.text.is_empty())
            .map(|m| ChatTurn {
                role: m.role,
                text: m.text.clone(),
            })
            .collect();

        let (tx, rx) = watch::channel(false);
        p.streaming = true;
        p.cancel_tx = Some(tx);
        (p.provider, assistant_id, turns, rx)
    };

    spawn_stream_task(
        app,
        state.panel.clone(),
        state.transport.clone(),
        provider,
        assistant_id,
        turns,
        cancel_rx,
    );

    Ok(assistant_id)
}

fn spawn_stream_task(
    app: tauri::AppHandle,
    panel_state: Arc<Mutex<PanelState>>,
    transport: ReqwestTransport,
    provider: LlmProvider,
    assistant_id: u64,
    turns: Vec<ChatTurn>,
    cancel_rx: watch::Receiver<bool>,
) {
    tauri::async_runtime::spawn(async move {
        let key = match get_api_key(provider.as_str()) {
            Ok(Some(k)) => k,
            Ok(None) => String::new(),
            Err(e) => {
                finish_with_error(
                    &app,
                    &panel_state,
                    assistant_id,
                    AiErrorKind::InvalidKey,
                    e.to_string(),
                );
                return;
            }
        };

        let _ = app.emit_to("mascot", "mascot:state", "thinking");
        let res = stream_chat(&transport, provider, &key, &turns, cancel_rx, |delta| {
            if let Ok(mut p) = panel_state.lock() {
                p.touch();
                if let Some(msg) = p.messages.iter_mut().find(|m| m.id == assistant_id) {
                    msg.text.push_str(delta);
                }
            }
            let _ = app.emit_to(
                "panel",
                "panel:token",
                StreamTokenPayload {
                    id: assistant_id,
                    delta: delta.to_string(),
                },
            );
        })
        .await;

        match res {
            Ok(full_text) => {
                if let Ok(mut p) = panel_state.lock() {
                    p.streaming = false;
                    p.cancel_tx = None;
                    p.touch();
                }
                let _ = app.emit_to("panel", "panel:done", assistant_id);
                let auto_speak = app
                    .state::<AppState>()
                    .config
                    .lock()
                    .map(|c| c.auto_speak_responses && !c.muted)
                    .unwrap_or(false);
                if auto_speak && !full_text.trim().is_empty() {
                    let app_tts = app.clone();
                    let _ = app.emit_to("mascot", "mascot:state", "speaking");
                    tauri::async_runtime::spawn(async move {
                        let _ = speak_text_internal(&app_tts, full_text).await;
                        let _ = app_tts.emit_to("mascot", "mascot:state", "idle");
                    });
                } else {
                    let _ = app.emit_to("mascot", "mascot:state", "success");
                    let app_idle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(1400)).await;
                        let _ = app_idle.emit_to("mascot", "mascot:state", "idle");
                    });
                }
            }
            Err(err) => {
                let _ = app.emit_to("mascot", "mascot:state", "error");
                finish_with_error(
                    &app,
                    &panel_state,
                    assistant_id,
                    err.kind(),
                    err.to_string(),
                );
            }
        }
    });
}

fn finish_with_error(
    app: &tauri::AppHandle,
    panel_state: &Arc<Mutex<PanelState>>,
    assistant_id: u64,
    kind: AiErrorKind,
    message: String,
) {
    if let Ok(mut p) = panel_state.lock() {
        p.streaming = false;
        p.cancel_tx = None;
        p.touch();
        if let Some(msg) = p.messages.iter_mut().find(|m| m.id == assistant_id) {
            msg.error = Some(kind);
            msg.error_message = Some(message.clone());
        }
    }
    let _ = app.emit_to(
        "panel",
        "panel:error",
        StreamErrorPayload {
            id: assistant_id,
            kind,
            message,
        },
    );
}

fn spawn_idle_panel_reaper(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            let state = app.state::<AppState>();
            let idle_limit = state
                .config
                .lock()
                .map(|c| c.panel_idle_destroy_secs)
                .unwrap_or(60)
                .max(10);

            if let Some(panel) = app.get_webview_window("panel") {
                let should_close = state
                    .panel
                    .lock()
                    .map(|p| !p.streaming && p.last_activity.elapsed() >= Duration::from_secs(idle_limit))
                    .unwrap_or(false);
                if should_close {
                    let _ = panel.close();
                    let _ = app.emit_to("mascot", "mascot:dock", ());
                }
            }

            if let Some(settings_win) = app.get_webview_window("settings") {
                let should_close = state
                    .settings_last_activity
                    .lock()
                    .map(|t| t.elapsed() >= Duration::from_secs(idle_limit))
                    .unwrap_or(false);
                if should_close {
                    let _ = settings_win.close();
                }
            }

            if let Some(notes_win) = app.get_webview_window("notes") {
                let should_close = state
                    .notes_last_activity
                    .lock()
                    .map(|t| t.elapsed() >= Duration::from_secs(idle_limit))
                    .unwrap_or(false);
                if should_close {
                    let _ = notes_win.close();
                }
            }

            let model_limit = state
                .config
                .lock()
                .map(|c| c.model_idle_unload_secs)
                .unwrap_or(120)
                .max(30);
            if let Ok(ts) = state.whisper_last_used.lock()
                && ts.elapsed() >= Duration::from_secs(model_limit)
                && let Ok(mut eng) = state.whisper_engine.lock()
                && eng.is_some()
            {
                *eng = None;
            }
            if let Ok(ts) = state.streaming_stt_last_used.lock()
                && ts.elapsed() >= Duration::from_secs(model_limit)
                && let Ok(mut eng) = state.streaming_stt_engine.lock()
                && eng.is_some()
            {
                *eng = None;
            }
            if let Ok(ts) = state.kokoro_last_used.lock()
                && ts.elapsed() >= Duration::from_secs(model_limit)
                && let Ok(mut eng) = state.kokoro_engine.lock()
                && eng.is_some()
            {
                *eng = None;
            }
        }
    });
}

fn spawn_idle_companion_loop(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_nudge = Instant::now() - Duration::from_secs(600);
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let state = app.state::<AppState>();
            if state.dictation_active.load(Ordering::Relaxed) {
                continue;
            }
            let (auto_speak, muted) = state
                .config
                .lock()
                .map(|c| (c.auto_speak_responses, c.muted))
                .unwrap_or((false, false));
            if muted || !auto_speak {
                continue;
            }
            let idle = user_idle_secs();
            if idle >= 90 && last_nudge.elapsed() >= Duration::from_secs(300) {
                last_nudge = Instant::now();
                let open_count = list_running_app_windows().len();
                let msg = if open_count > 0 {
                    format!(
                        "Hey, your mouse has been still for a bit. You have {open_count} apps open — do you want me to do anything?"
                    )
                } else {
                    "Hey, your mouse has been still for a bit. Do you want me to do anything?".to_string()
                };
                show_notice_toast(&app, "Pokey", &msg);
                let _ = speak_text_internal(&app, msg).await;
            }
        }
    });
}

fn setup_tray(app: &tauri::App, initial_muted: bool) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Ask Pokey", true, None::<&str>)?;
    let dictate = MenuItem::with_id(app, "dictate", "Dictate", true, None::<&str>)?;
    let notes = MenuItem::with_id(app, "notes", "Notes", true, None::<&str>)?;
    let capture = MenuItem::with_id(app, "capture", "Capture region", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Mute voice", true, initial_muted, None::<&str>)?;
    let dock_left = MenuItem::with_id(app, "dock_left", "Dock on left edge", true, None::<&str>)?;
    let dock_right = MenuItem::with_id(app, "dock_right", "Dock on right edge", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open,
            &dictate,
            &notes,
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
        .tooltip("Pokey")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => toggle_mascot_and_panel(app),
            "dictate" => trigger_dictate(app, false),
            "notes" => {
                let _ = open_notes_with_text(app, None);
            }
            "capture" => trigger_region_capture(app),
            "settings" => {
                let _ = open_settings_window(app);
            }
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
                    position_panel(app, &guard);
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
                open_or_toggle_menu(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

fn matches_chord(shortcut: &tauri_plugin_global_shortcut::Shortcut, chord: &str) -> bool {
    chord
        .trim()
        .parse::<tauri_plugin_global_shortcut::Shortcut>()
        .map(|parsed| parsed == *shortcut)
        .unwrap_or(false)
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let log_path = app_data_dir().join("crash.log");
        if let Some(p) = log_path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let line = format!("[panic] {info}\n");
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        eprintln!("{line}");
    }));

    let initial_cfg = load_config_from(&config_path()).unwrap_or_default();
    let initial_muted = initial_cfg.muted;
    let initial_provider = LlmProvider::from_str_lossy(&initial_cfg.active_provider);

    tauri::Builder::default()
        .manage(AppState {
            config: Mutex::new(initial_cfg),
            panel: Arc::new(Mutex::new(PanelState::new(initial_provider))),
            transport: ReqwestTransport::new(),
            captured_screen: Mutex::new(None),
            captured_bmp: Mutex::new(None),
            captured_target: Mutex::new(None),
            last_external_target: Mutex::new(None),
            typing_cancel: Arc::new(AtomicBool::new(false)),
            dictation_active: Arc::new(AtomicBool::new(false)),
            dictation_cancel: Arc::new(AtomicBool::new(false)),
            dictation_stop_tx: Mutex::new(None),
            dictation_phase: Mutex::new("listening".to_string()),
            dictation_pcm_buf: Arc::new(Mutex::new(Vec::new())),
            dictation_web_rms: Arc::new(AtomicU32::new(0)),
            notes_pending_text: Mutex::new(None),
            settings_last_activity: Mutex::new(Instant::now()),
            notes_last_activity: Mutex::new(Instant::now()),
            whisper_engine: Arc::new(Mutex::new(None)),
            whisper_last_used: Arc::new(Mutex::new(Instant::now())),
            streaming_stt_engine: Arc::new(Mutex::new(None)),
            streaming_stt_last_used: Arc::new(Mutex::new(Instant::now())),
            parakeet_engine: Arc::new(Mutex::new(None)),
            kokoro_engine: Arc::new(Mutex::new(None)),
            kokoro_last_used: Arc::new(Mutex::new(Instant::now())),
            tts_cancel: Arc::new(AtomicBool::new(false)),
            pending_close_app: Mutex::new(None),
            wake_word_running: Arc::new(AtomicBool::new(false)),
            last_dictation_hwnd: Mutex::new(None),
            last_listening_placement: Mutex::new(None),
            last_panel_placement: Mutex::new(None),
            last_do_placement: Mutex::new(None),
            panel_non_activating: AtomicBool::new(false),
        })
        .register_uri_scheme_protocol("capture", |ctx, _req| {
            let state = ctx.app_handle().state::<AppState>();
            let bytes = state
                .captured_bmp
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_default();
            Response::builder()
                .status(200)
                .header("Content-Type", "image/bmp")
                .header("Access-Control-Allow-Origin", "*")
                .body(bytes)
                .unwrap_or_else(|_| Response::new(Vec::new()))
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            open_or_toggle_menu(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let cfg = app
                        .state::<AppState>()
                        .config
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    if matches_chord(shortcut, &cfg.dictate_hotkey) {
                        trigger_dictate(app, false);
                    } else if matches_chord(shortcut, &cfg.ask_hotkey) {
                        if let Some(p) = app.get_webview_window("panel") {
                            let _ = p.close();
                            let _ = app.emit_to("mascot", "mascot:dock", ());
                        } else {
                            let _ = app.emit_to("mascot", "mascot:open", ());
                            let _ = open_or_focus_panel(app, false);
                            let _ = app.emit_to("panel", "panel:mode", "ask");
                        }
                    } else if matches_chord(shortcut, &cfg.do_hotkey) {
                        if let Some(d) = app.get_webview_window("do") {
                            let _ = d.close();
                            let _ = app.emit_to("mascot", "mascot:dock", ());
                        } else {
                            let _ = open_do_window(app);
                        }
                    } else if matches_chord(shortcut, &cfg.capture_hotkey) {
                        if let Some(ov) = app.get_webview_window("overlay") {
                            let _ = ov.close();
                        } else {
                            trigger_region_capture(app);
                        }
                    } else if matches_chord(shortcut, &cfg.toggle_hotkey) {
                        open_or_toggle_menu(app);
                    } else if matches_chord(shortcut, "Escape") {
                        let _ = app.global_shortcut().unregister("Escape");
                        if let Some(ov) = app.get_webview_window("overlay") {
                            let _ = ov.close();
                        }
                        let state = app.state::<AppState>();
                        if let Ok(mut g) = state.captured_screen.lock() {
                            *g = None;
                        }
                        if let Ok(mut g) = state.captured_bmp.lock() {
                            *g = None;
                        }
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            let label = window.label();
            let state = window.app_handle().state::<AppState>();
            if label == "panel"
                && let Ok(mut p) = state.panel.lock()
            {
                p.touch();
            } else if label == "settings"
                && let Ok(mut t) = state.settings_last_activity.lock()
            {
                *t = Instant::now();
            } else if label == "notes"
                && let Ok(mut t) = state.notes_last_activity.lock()
            {
                *t = Instant::now();
            } else if label == "overlay" && matches!(event, WindowEvent::Destroyed) {
                let _ = window.app_handle().global_shortcut().unregister("Escape");
            }
            if let WindowEvent::Resized(sz) = event {
                let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
                let lw = (sz.width as f64 / scale).round() as i32;
                let lh = (sz.height as f64 / scale).round() as i32;
                if lw > 120 && lh > 120
                    && matches!(label, "panel" | "do" | "settings" | "notes")
                    && let Ok(mut g) = state.config.lock()
                {
                    match label {
                        "panel" => {
                            g.panel_w = (lw - POPUP_SHADOW_PAD * 2).clamp(280, 900);
                            g.panel_h = (lh - POPUP_SHADOW_PAD * 2).clamp(220, 900);
                        }
                        "do" => {
                            g.do_w = (lw - POPUP_SHADOW_PAD * 2).clamp(280, 900);
                            g.do_h = (lh - POPUP_SHADOW_PAD * 2).clamp(180, 700);
                        }
                        "settings" => {
                            g.settings_w = lw.clamp(360, 1000);
                            g.settings_h = lh.clamp(400, 1000);
                        }
                        "notes" => {
                            g.notes_w = lw.clamp(360, 1200);
                            g.notes_h = lh.clamp(300, 1000);
                        }
                        _ => {}
                    }
                    let _ = save_config_to(&config_path(), &g);
                }
            }
            if label == "mascot" && matches!(event, WindowEvent::Focused(false)) {
                let app = window.app_handle();
                if app.get_webview_window("panel").is_none()
                    && app.get_webview_window("menu").is_none()
                {
                    let _ = window.emit("mascot:dock", ());
                }
            }
        })
        .setup(move |app| {
            setup_tray(app, initial_muted)?;
            let cfg = app
                .state::<AppState>()
                .config
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            register_all_shortcuts(app.handle(), &cfg);
            position_mascot(app.handle(), &cfg);
            if let Some(win) = app.get_webview_window("mascot") {
                apply_no_activate_window(&win);
                let _ = win.show();
            }
            spawn_idle_panel_reaper(app.handle().clone());
            spawn_idle_companion_loop(app.handle().clone());
            if cfg.wake_word_enabled {
                spawn_wake_word_loop(app.handle().clone());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            health_check,
            mascot_ready,
            toggle_menu,
            close_menu,
            menu_ready,
            menu_action,
            listening_ready,
            push_dictation_pcm,
            dictation_mic_error,
            get_mic_device_id,
            retry_dictation,
            undo_last_dictation,
            stop_dictation,
            cancel_dictation,
            open_settings,
            settings_ready,
            save_settings,
            close_settings,
            notes_bootstrap,
            list_notes,
            save_note,
            close_notes,
            speak_text,
            stop_speaking,
            download_local_models,
            get_model_packs,
            download_model_pack,
            delete_model_pack_cmd,
            list_installed_apps,
            open_app,
            request_close_app,
            confirm_ready,
            confirm_close_app,
            cancel_close_app,
            execute_do_command,
            transcribe_audio_snippet,
            panel_ready,
            do_ready,
            get_popup_timings,
            debug_list_windows,
            check_for_update,
            install_update,
            set_dock_config,
            toggle_panel,
            get_panel_state,
            set_provider,
            save_api_key,
            send_chat_message,
            cancel_chat_stream,
            retry_last_message,
            clear_chat,
            get_overlay_bounds,
            cancel_region_capture,
            clear_result_card,
            submit_region_action,
            copy_text,
            type_text,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mini Jarvis");
}
