import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { wireWindowDragAndResize } from "./window-chrome";

wireWindowDragAndResize(".settings-head", ".settings-shell");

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
  mic_device_id: string;
  auto_update: boolean;
  auto_speak_responses: boolean;
  kokoro_voice: string;
  appear_ms: number;
  disappear_ms: number;
  result_stay_secs: number;
  answer_stay_secs: number;
  menu_stay_secs: number;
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
const micDeviceSel = document.getElementById("mic-device") as HTMLSelectElement;
const autoUpdateChk = document.getElementById("auto-update") as HTMLInputElement;
const kokoroVoiceSel = document.getElementById("kokoro-voice") as HTMLSelectElement;
const autoSpeakChk = document.getElementById("auto-speak") as HTMLInputElement;
const conflictBanner = document.getElementById("conflict-banner") as HTMLDivElement;
const keysStatus = document.getElementById("keys-status") as HTMLSpanElement;
const modelsStatus = document.getElementById("models-status") as HTMLSpanElement;
const updateStatus = document.getElementById("update-status") as HTMLSpanElement;
const saveStatus = document.getElementById("save-status") as HTMLSpanElement;
const settingsGear = document.getElementById("settings-gear") as HTMLButtonElement | null;
const gearEyes = document.getElementById("gear-eyes") as SVGGElement | null;
const timingSlidersEl = document.getElementById("timing-sliders") as HTMLDivElement | null;
const timingPreviewEl = document.getElementById("timing-preview") as HTMLDivElement | null;
const timingSumEl = document.getElementById("timing-sum") as HTMLParagraphElement | null;

interface TimingState {
  in: number;
  out: number;
  hd: number;
  ha: number;
  hm: number;
}

const DEFAULT_TIMINGS: TimingState = { in: 450, out: 180, hd: 1.7, ha: 0, hm: 5 };
let timings: TimingState = { ...DEFAULT_TIMINGS };
let prevTimer: number | null = null;

const SLIDER_SPECS: Array<[keyof TimingState, string, number, number, number, string | null]> = [
  ["in", "Appear animation", 150, 900, 10, null],
  ["out", "Disappear animation", 80, 600, 10, null],
  ["hd", "Dictation and command result stays", 0.5, 10, 0.1, null],
  ["ha", "Answer popup stays", 0, 30, 1, "Until I close it"],
  ["hm", "Menu closes after", 0, 10, 1, "Never"],
];

function fmtTiming(k: keyof TimingState, v: number, zeroLbl: string | null): string {
  if (v === 0 && zeroLbl) return zeroLbl;
  return k === "in" || k === "out" ? `${v} ms` : `${v} s`;
}

function applyTimingVars(): void {
  document.documentElement.style.setProperty("--in", `${timings.in}ms`);
  document.documentElement.style.setProperty("--out", `${timings.out}ms`);
  if (timingSumEl) {
    timingSumEl.textContent = `Appears in ${timings.in} ms, leaves in ${timings.out} ms, results hide after ${timings.hd} s`;
  }
}

function buildTimingSliders(): void {
  if (!timingSlidersEl) return;
  timingSlidersEl.innerHTML = SLIDER_SPECS.map(
    ([k, label, min, max, step, zeroLbl]) =>
      `<label class="sl"><span>${label}</span><b id="tv_${k}">${fmtTiming(k, timings[k], zeroLbl)}</b><input type="range" min="${min}" max="${max}" step="${step}" value="${timings[k]}" data-t="${k}"></label>`
  ).join("");
}

function replayTimingPreview(): void {
  if (!timingPreviewEl) return;
  if (prevTimer !== null) clearTimeout(prevTimer);
  timingPreviewEl.innerHTML =
    '<div class="pvs-pop" id="pvs-pop"><span style="width:18px;height:18px;border-radius:5px;background:var(--ok);display:inline-block"></span><b>Typed 14 words</b><em style="color:var(--mu);font-style:normal;font-size:12px">Gmail</em></div>';
  const pop = document.getElementById("pvs-pop");
  if (!pop) return;
  void pop.offsetWidth;
  pop.classList.add("on");
  prevTimer = window.setTimeout(() => {
    pop.classList.remove("on");
    pop.classList.add("out");
  }, timings.in + timings.hd * 1000);
}

timingSlidersEl?.addEventListener("input", (e) => {
  const inp = e.target as HTMLInputElement | null;
  const k = inp?.dataset.t as keyof TimingState | undefined;
  if (!k || !inp) return;
  timings[k] = Number(inp.value);
  const spec = SLIDER_SPECS.find((x) => x[0] === k);
  const lbl = document.getElementById(`tv_${k}`);
  if (lbl) lbl.textContent = fmtTiming(k, timings[k], spec ? spec[5] : null);
  applyTimingVars();
});

timingSlidersEl?.addEventListener("change", replayTimingPreview);
document.getElementById("replay-preview-btn")?.addEventListener("click", replayTimingPreview);
document.getElementById("reset-timings-btn")?.addEventListener("click", () => {
  timings = { ...DEFAULT_TIMINGS };
  buildTimingSliders();
  applyTimingVars();
  replayTimingPreview();
});

window.addEventListener("pointermove", (e) => {
  if (!settingsGear || !gearEyes) return;
  const r = settingsGear.getBoundingClientRect();
  const dx = e.clientX - (r.left + r.width / 2);
  const dy = e.clientY - (r.top + r.height / 2);
  const d = Math.hypot(dx, dy) || 1;
  const k = Math.min(1, d / 160) * 1.6;
  gearEyes.style.transform = `translate(${((dx / d) * k).toFixed(2)}px, ${((dy / d) * k).toFixed(2)}px)`;
});

async function loadMicDevices(selectedId: string): Promise<void> {
  if (!micDeviceSel || !navigator.mediaDevices?.enumerateDevices) return;
  try {
    const devs = await navigator.mediaDevices.enumerateDevices();
    const inputs = devs.filter((d) => d.kind === "audioinput" && d.deviceId !== "default" && d.deviceId !== "communications");
    micDeviceSel.innerHTML = '<option value="">Windows Default</option>';
    inputs.forEach((d, idx) => {
      const opt = document.createElement("option");
      opt.value = d.deviceId;
      opt.textContent = d.label.replace(/^(?:Default|Communications)\s*-\s*/i, "").trim() || `Microphone ${idx + 1}`;
      micDeviceSel.appendChild(opt);
    });
    micDeviceSel.value = selectedId || "";
  } catch {
    // ignore if enumerateDevices is blocked
  }
}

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
  void loadMicDevices(s.mic_device_id || "");
  autoUpdateChk.checked = s.auto_update;
  kokoroVoiceSel.value = s.kokoro_voice;
  autoSpeakChk.checked = s.auto_speak_responses;
  timings = {
    in: s.appear_ms ?? 450,
    out: s.disappear_ms ?? 180,
    hd: s.result_stay_secs ?? 1.7,
    ha: s.answer_stay_secs ?? 0,
    hm: s.menu_stay_secs ?? 5,
  };
  buildTimingSliders();
  applyTimingVars();
  replayTimingPreview();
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
        mic_device_id: micDeviceSel?.value || "",
        auto_update: autoUpdateChk.checked,
        auto_speak_responses: autoSpeakChk.checked,
        kokoro_voice: kokoroVoiceSel.value,
        appear_ms: timings.in,
        disappear_ms: timings.out,
        result_stay_secs: timings.hd,
        answer_stay_secs: timings.ha,
        menu_stay_secs: timings.hm,
      },
    });
    applyState(updated);
    settingsGear?.classList.add("sv");
    setTimeout(() => settingsGear?.classList.remove("sv"), 1500);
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

let dlStep = 0;
let dlStartedAt = 0;

function formatEta(secs: number): string {
  if (!Number.isFinite(secs) || secs <= 0) return "";
  if (secs < 60) return `~${Math.ceil(secs)}s left`;
  const m = Math.floor(secs / 60);
  const s = Math.ceil(secs % 60);
  return `~${m}m ${s}s left`;
}

void listen<ModelDownloadProgress>("models:download-progress", (e) => {
  const p = e.payload;
  if (p.step !== dlStep || p.downloaded === 0) {
    dlStep = p.step;
    dlStartedAt = performance.now();
  }
  if (dlProgress) dlProgress.hidden = false;
  const dlMb = (p.downloaded / (1024 * 1024)).toFixed(1);
  const elapsedSec = Math.max(0.2, (performance.now() - dlStartedAt) / 1000);
  const bps = p.downloaded / elapsedSec;
  const mbps = (bps / (1024 * 1024)).toFixed(1);
  if (p.total && p.total > 0) {
    const pct = Math.min(100, Math.round((p.downloaded / p.total) * 100));
    const totMb = (p.total / (1024 * 1024)).toFixed(1);
    const eta = bps > 1024 ? formatEta((p.total - p.downloaded) / bps) : "";
    if (dlFill) dlFill.style.width = `${pct}%`;
    if (dlLabel) {
      dlLabel.textContent = `[${p.step}/${p.total_steps}] ${p.label}: ${dlMb} / ${totMb} MB (${pct}%) · ${mbps} MB/s${eta ? ` · ${eta}` : ""}`;
    }
  } else {
    if (dlFill) dlFill.style.width = "35%";
    if (dlLabel) dlLabel.textContent = `[${p.step}/${p.total_steps}] ${p.label}: ${dlMb} MB · ${mbps} MB/s`;
  }
});

interface UpdateCheckResult {
  update_available: boolean;
  current_size: number;
  remote_size: number;
  published_at: string;
  download_url: string;
}

document.getElementById("update-now-btn")?.addEventListener("click", async () => {
  updateStatus.textContent = "Checking GitHub releases...";
  updateStatus.className = "status-msg";
  try {
    const info = await invoke<UpdateCheckResult>("check_for_update");
    if (!info.update_available) {
      updateStatus.textContent = "Already up to date";
      updateStatus.className = "status-msg ok";
      return;
    }
    const mb = (info.remote_size / (1024 * 1024)).toFixed(1);
    updateStatus.textContent = `Downloading update (${mb} MB)...`;
    if (dlProgress) dlProgress.hidden = false;
    await invoke("install_update");
  } catch (err) {
    updateStatus.textContent = String(err);
    updateStatus.className = "status-msg err";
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

const modelPacksEl = document.getElementById("model-packs") as HTMLDivElement | null;

interface ModelPackStatus {
  id: string;
  name: string;
  description: string;
  installed: boolean;
  size_mb: number;
}

let pendingDeleteId: string | null = null;

function renderModelPacks(packs: ModelPackStatus[]): void {
  if (!modelPacksEl) return;
  modelPacksEl.innerHTML = "";
  for (const p of packs) {
    const card = document.createElement("div");
    card.className = "mp-card";
    const info = document.createElement("div");
    info.className = "mp-info";
    const nm = document.createElement("div");
    nm.className = "mp-name";
    nm.textContent = p.name;
    const desc = document.createElement("div");
    desc.className = "mp-desc";
    desc.textContent = p.installed
      ? `Installed (${p.size_mb.toFixed(1)} MB) · ${p.description}`
      : p.description;
    info.append(nm, desc);

    const act = document.createElement("div");
    act.className = "mp-act";
    if (!p.installed) {
      const dlBtn = document.createElement("button");
      dlBtn.type = "button";
      dlBtn.className = "btn-secondary";
      dlBtn.textContent = "Download";
      dlBtn.onclick = async () => {
        modelsStatus.textContent = `Downloading ${p.name}...`;
        modelsStatus.className = "status-msg";
        if (dlProgress) dlProgress.hidden = false;
        try {
          const next = await invoke<ModelPackStatus[]>("download_model_pack", { id: p.id });
          renderModelPacks(next);
          modelsStatus.textContent = `${p.name} ready`;
          modelsStatus.className = "status-msg ok";
        } catch (err) {
          modelsStatus.textContent = String(err);
          modelsStatus.className = "status-msg err";
        }
      };
      act.appendChild(dlBtn);
    } else if (pendingDeleteId === p.id) {
      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.className = "btn-secondary";
      cancelBtn.textContent = "Cancel";
      cancelBtn.onclick = () => {
        pendingDeleteId = null;
        renderModelPacks(packs);
      };
      const confirmBtn = document.createElement("button");
      confirmBtn.type = "button";
      confirmBtn.className = "btn-danger";
      confirmBtn.textContent = "Confirm Delete";
      confirmBtn.onclick = async () => {
        pendingDeleteId = null;
        try {
          const next = await invoke<ModelPackStatus[]>("delete_model_pack_cmd", { id: p.id });
          renderModelPacks(next);
          modelsStatus.textContent = `Deleted ${p.name}`;
          modelsStatus.className = "status-msg";
        } catch (err) {
          modelsStatus.textContent = String(err);
          modelsStatus.className = "status-msg err";
        }
      };
      act.append(cancelBtn, confirmBtn);
    } else {
      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "btn-danger";
      delBtn.textContent = "Delete";
      delBtn.onclick = () => {
        pendingDeleteId = p.id;
        renderModelPacks(packs);
      };
      act.appendChild(delBtn);
    }
    card.append(info, act);
    modelPacksEl.appendChild(card);
  }
}

void invoke<ModelPackStatus[]>("get_model_packs").then(renderModelPacks);

void invoke<SettingsState>("settings_ready").then(applyState);
