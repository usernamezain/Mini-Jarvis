import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface SettingsState {
  active_provider: "gemini";
  gemini_model: string;
  has_gemini_key: boolean;
  dictate_hotkey: string;
  ask_hotkey: string;
  do_hotkey: string;
  capture_hotkey: string;
  toggle_hotkey: string;
  dock_edge: "left" | "right";
  app_allow_list: string[];
  theme: "dark" | "midnight" | "oled";
  typing_delay_ms: number;
  accurate_dictation_mode: boolean;
  wake_word_enabled: boolean;
  auto_speak_responses: boolean;
  kokoro_voice: string;
  conflicts: string[];
}

const gemModelIn = document.getElementById("gemini-model") as HTMLInputElement;
const gemKeyIn = document.getElementById("gemini-key") as HTMLInputElement;
const gemBadge = document.getElementById("gem-badge") as HTMLElement;
const scDictate = document.getElementById("sc-dictate") as HTMLInputElement;
const scAsk = document.getElementById("sc-ask") as HTMLInputElement;
const scDo = document.getElementById("sc-do") as HTMLInputElement;
const scCapture = document.getElementById("sc-capture") as HTMLInputElement;
const scToggle = document.getElementById("sc-toggle") as HTMLInputElement;
const dockEdgeSel = document.getElementById("dock-edge") as HTMLSelectElement;
const allowListIn = document.getElementById("allow-list") as HTMLInputElement;
const themeSel = document.getElementById("theme-select") as HTMLSelectElement;
const typingSpeedSel = document.getElementById("typing-speed") as HTMLSelectElement;
const accurateModeChk = document.getElementById("accurate-mode") as HTMLInputElement;
const wakeWordChk = document.getElementById("wake-word") as HTMLInputElement;
const kokoroVoiceSel = document.getElementById("kokoro-voice") as HTMLSelectElement;
const autoSpeakChk = document.getElementById("auto-speak") as HTMLInputElement;
const conflictBanner = document.getElementById("conflict-banner") as HTMLDivElement;
const keysStatus = document.getElementById("keys-status") as HTMLSpanElement;
const modelsStatus = document.getElementById("models-status") as HTMLSpanElement;
const saveStatus = document.getElementById("save-status") as HTMLSpanElement;

function applyState(s: SettingsState): void {
  gemModelIn.value = s.gemini_model;
  gemBadge.textContent = s.has_gemini_key ? "Stored" : "Not set";
  gemBadge.classList.toggle("ok", s.has_gemini_key);
  scDictate.value = s.dictate_hotkey;
  scAsk.value = s.ask_hotkey;
  scDo.value = s.do_hotkey;
  scCapture.value = s.capture_hotkey;
  scToggle.value = s.toggle_hotkey;
  dockEdgeSel.value = s.dock_edge;
  allowListIn.value = s.app_allow_list.join(", ");
  themeSel.value = s.theme;
  typingSpeedSel.value = String(s.typing_delay_ms);
  accurateModeChk.checked = s.accurate_dictation_mode;
  wakeWordChk.checked = s.wake_word_enabled;
  kokoroVoiceSel.value = s.kokoro_voice;
  autoSpeakChk.checked = s.auto_speak_responses;
  if (s.conflicts.length > 0) {
    conflictBanner.textContent = `Shortcut conflict: ${s.conflicts.join("; ")}`;
    conflictBanner.classList.remove("hidden");
  } else {
    conflictBanner.textContent = "";
    conflictBanner.classList.add("hidden");
  }
}

document.getElementById("close-btn")?.addEventListener("click", () => {
  void invoke("close_settings");
});

document.getElementById("save-keys-btn")?.addEventListener("click", async () => {
  keysStatus.textContent = "Saving...";
  keysStatus.className = "status-msg";
  try {
    if (gemKeyIn.value.trim()) {
      await invoke("save_api_key", { provider: "gemini", key: gemKeyIn.value.trim() });
      gemKeyIn.value = "";
    }
    const next = await invoke<SettingsState>("settings_ready");
    applyState(next);
    keysStatus.textContent = "Saved to Credential Manager";
    keysStatus.className = "status-msg ok";
  } catch (err) {
    keysStatus.textContent = String(err);
    keysStatus.className = "status-msg err";
  }
});

document.getElementById("save-settings-btn")?.addEventListener("click", async () => {
  saveStatus.textContent = "Saving...";
  saveStatus.className = "status-msg";
  try {
    const allowList = allowListIn.value
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const updated = await invoke<SettingsState>("save_settings", {
      payload: {
        active_provider: "gemini",
        gemini_model: gemModelIn.value.trim(),
        dictate_hotkey: scDictate.value.trim(),
        ask_hotkey: scAsk.value.trim(),
        do_hotkey: scDo.value.trim(),
        capture_hotkey: scCapture.value.trim(),
        toggle_hotkey: scToggle.value.trim(),
        dock_edge: dockEdgeSel.value,
        app_allow_list: allowList,
        theme: themeSel.value,
        typing_delay_ms: Number(typingSpeedSel.value || 18),
        accurate_dictation_mode: accurateModeChk.checked,
        wake_word_enabled: wakeWordChk.checked,
        auto_speak_responses: autoSpeakChk.checked,
        kokoro_voice: kokoroVoiceSel.value,
      },
    });
    applyState(updated);
    saveStatus.textContent = updated.conflicts.length > 0 ? "Saved with shortcut conflict" : "Settings saved";
    saveStatus.className = updated.conflicts.length > 0 ? "status-msg err" : "status-msg ok";
  } catch (err) {
    saveStatus.textContent = String(err);
    saveStatus.className = "status-msg err";
  }
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    void invoke("close_settings");
  }
});

const dlProgress = document.getElementById("dl-progress") as HTMLDivElement | null;
const dlFill = document.getElementById("dl-fill") as HTMLDivElement | null;
const dlLabel = document.getElementById("dl-label") as HTMLSpanElement | null;

interface ModelDownloadProgress {
  label: string;
  downloaded: number;
  total: number | null;
  step: number;
  total_steps: number;
}

void listen<ModelDownloadProgress>("models:download-progress", (e) => {
  const p = e.payload;
  if (dlProgress) dlProgress.hidden = false;
  const dlMb = (p.downloaded / (1024 * 1024)).toFixed(1);
  if (p.total && p.total > 0) {
    const pct = Math.min(100, Math.round((p.downloaded / p.total) * 100));
    const totMb = (p.total / (1024 * 1024)).toFixed(1);
    if (dlFill) dlFill.style.width = `${pct}%`;
    if (dlLabel) dlLabel.textContent = `[${p.step}/${p.total_steps}] ${p.label}: ${dlMb} / ${totMb} MB (${pct}%)`;
  } else {
    if (dlFill) dlFill.style.width = "35%";
    if (dlLabel) dlLabel.textContent = `[${p.step}/${p.total_steps}] ${p.label}: ${dlMb} MB`;
  }
});

document.getElementById("download-models-btn")?.addEventListener("click", async () => {
  modelsStatus.textContent = "Downloading...";
  modelsStatus.className = "status-msg";
  if (dlProgress) dlProgress.hidden = false;
  if (dlFill) dlFill.style.width = "0%";
  if (dlLabel) dlLabel.textContent = "Starting downloads...";
  try {
    await invoke("download_local_models");
    if (dlFill) dlFill.style.width = "100%";
    if (dlLabel) dlLabel.textContent = "All local models downloaded";
    modelsStatus.textContent = "Models ready";
    modelsStatus.className = "status-msg ok";
  } catch (err) {
    modelsStatus.textContent = String(err);
    modelsStatus.className = "status-msg err";
  }
});

void invoke<SettingsState>("settings_ready").then(applyState);
