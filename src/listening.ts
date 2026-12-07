import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface ListeningStatePayload {
  phase: "listening" | "transcribing";
  target_title?: string | null;
  live_text?: string | null;
  first_word_ms?: number | null;
  mic_rms?: number | null;
  status_hint?: string | null;
}

const card = document.getElementById("listen-card") as HTMLElement | null;
const stateLbl = document.getElementById("state-lbl") as HTMLSpanElement | null;
const targetLbl = document.getElementById("target-lbl") as HTMLSpanElement | null;
const liveTextEl = document.getElementById("live-text") as HTMLDivElement | null;
const latLbl = document.getElementById("lat-lbl") as HTMLSpanElement | null;
const hintLbl = document.getElementById("hint-lbl") as HTMLSpanElement | null;
const stopBtn = document.getElementById("stop-btn") as HTMLButtonElement | null;
const wv = document.getElementById("waveform") as HTMLDivElement | null;

if (wv && wv.childElementCount === 0) {
  for (let i = 0; i < 28; i += 1) {
    const bar = document.createElement("i");
    bar.style.setProperty("--i", String(i));
    wv.appendChild(bar);
  }
}

function updateWaveform(rms: number | null | undefined): void {
  if (!wv) return;
  if (typeof rms !== "number") {
    wv.classList.remove("live-rms");
    return;
  }
  wv.classList.add("live-rms");
  const norm = Math.min(1, Math.pow(Math.max(0, rms) * 14, 0.72));
  const bars = wv.children;
  const mid = (bars.length - 1) / 2;
  const t = performance.now() / 160;
  for (let i = 0; i < bars.length; i += 1) {
    const bar = bars[i] as HTMLElement;
    const dist = Math.abs(i - mid) / (mid || 1);
    const env = Math.max(0.25, 1 - dist * 0.65);
    const ripple = 0.65 + 0.35 * Math.sin(t + i * 0.65);
    const h = 4 + norm * 20 * env * ripple;
    bar.style.height = `${h.toFixed(1)}px`;
    bar.style.opacity = (0.35 + norm * 0.65).toFixed(2);
  }
}

function applyState(payload: ListeningStatePayload): void {
  const isTranscribing = payload.phase === "transcribing";
  card?.classList.toggle("st-l", !isTranscribing);
  card?.classList.toggle("st-t", isTranscribing);
  if (stateLbl) {
    stateLbl.textContent = isTranscribing ? "Transcribing..." : "Live Dictating";
  }
  if (targetLbl) {
    targetLbl.textContent = payload.target_title?.trim() || "Notes fallback";
  }
  if (liveTextEl) {
    const txt = payload.live_text?.trim();
    const hint = payload.status_hint?.trim();
    if (txt) {
      liveTextEl.textContent = txt;
    } else if (hint) {
      liveTextEl.textContent = hint;
    } else if (typeof payload.live_text === "string") {
      liveTextEl.textContent = "Speak now...";
    }
  }
  if (latLbl && typeof payload.first_word_ms === "number") {
    latLbl.textContent = `1st word ${payload.first_word_ms} ms`;
  }
  if (hintLbl) {
    hintLbl.textContent = isTranscribing ? "Accurate mode" : "Esc cancel";
  }
  if (stopBtn) {
    stopBtn.disabled = isTranscribing;
  }
  updateWaveform(isTranscribing ? null : payload.mic_rms);
}

stopBtn?.addEventListener("click", () => {
  void invoke("stop_dictation");
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    void invoke("cancel_dictation");
  }
});

void listen<ListeningStatePayload>("listening:state", (e) => {
  applyState(e.payload);
});

void invoke<ListeningStatePayload>("listening_ready").then(applyState);
