import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface ListeningStatePayload {
  phase: "listening" | "transcribing";
  target_title?: string | null;
  live_text?: string | null;
  first_word_ms?: number | null;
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
  if (liveTextEl && typeof payload.live_text === "string") {
    liveTextEl.textContent = payload.live_text.trim() || "Speak now...";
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
