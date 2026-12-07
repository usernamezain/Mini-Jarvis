import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyPopupTimings } from "./timings";

void applyPopupTimings();

interface ListeningStatePayload {
  phase: "listening" | "transcribing" | "typing" | "done" | "error";
  target_title?: string | null;
  live_text?: string | null;
  committed_text?: string | null;
  pending_word?: string | null;
  first_word_ms?: number | null;
  mic_rms?: number | null;
  status_hint?: string | null;
  word_count?: number | null;
  error_title?: string | null;
  error_message?: string | null;
}

interface PlacementPayload {
  flipped_up: boolean;
  tail_x: number;
}

const card = document.getElementById("listen-card") as HTMLElement | null;
const mk = document.getElementById("ls-mk") as HTMLElement | null;
const stateLbl = document.getElementById("state-lbl") as HTMLElement | null;
const targetLbl = document.getElementById("target-lbl") as HTMLElement | null;
const wvWrap = document.getElementById("wv-wrap") as HTMLDivElement | null;
const txWrap = document.getElementById("tx-wrap") as HTMLDivElement | null;
const committedEl = document.getElementById("committed-tx") as HTMLSpanElement | null;
const pendingEl = document.getElementById("pending-tx") as HTMLElement | null;
const errMsgEl = document.getElementById("err-msg") as HTMLParagraphElement | null;
const ftListen = document.getElementById("ft-listen") as HTMLDivElement | null;
const ftTyping = document.getElementById("ft-typing") as HTMLDivElement | null;
const ftError = document.getElementById("ft-error") as HTMLDivElement | null;
const ftDone = document.getElementById("ft-done") as HTMLDivElement | null;
const latLbl = document.getElementById("lat-lbl") as HTMLSpanElement | null;
const latLblT = document.getElementById("lat-lbl-t") as HTMLSpanElement | null;

if (wvWrap && wvWrap.childElementCount === 0) {
  for (let i = 0; i < 22; i += 1) {
    const bar = document.createElement("i");
    wvWrap.appendChild(bar);
  }
}

requestAnimationFrame(() => card?.classList.add("on"));

function applyPlacement(p: PlacementPayload): void {
  if (!card) return;
  card.classList.toggle("up", p.flipped_up);
  card.style.setProperty("--tx", `${p.tail_x}px`);
  card.style.setProperty("--ox", `${p.tail_x}px`);
}

function updateWaveform(rms: number | null | undefined, frozen: boolean): void {
  if (!wvWrap) return;
  const bars = wvWrap.children;
  if (frozen) {
    for (let i = 0; i < bars.length; i += 1) {
      const bar = bars[i] as HTMLElement;
      const h = 0.25 + Math.abs(Math.sin(i * 1.9)) * 0.45;
      bar.style.transform = `scaleY(${h.toFixed(2)})`;
      bar.style.opacity = "0.55";
    }
    return;
  }
  const r = typeof rms === "number" ? rms : 0;
  const norm = Math.min(1, Math.pow(Math.max(0, r) * 36, 0.65));
  const mid = (bars.length - 1) / 2;
  const t = performance.now() / 160;
  for (let i = 0; i < bars.length; i += 1) {
    const bar = bars[i] as HTMLElement;
    const dist = Math.abs(i - mid) / (mid || 1);
    const env = Math.max(0.25, 1 - dist * 0.65);
    const ripple = 0.65 + 0.35 * Math.sin(t + i * 0.65);
    const sy = 0.14 + norm * 0.86 * env * ripple;
    bar.style.transform = `scaleY(${sy.toFixed(2)})`;
    bar.style.opacity = (0.38 + norm * 0.62).toFixed(2);
  }
}

function setMascotClass(cls: "listen" | "ok" | "err"): void {
  if (!mk) return;
  mk.classList.remove("listen", "ok", "err");
  mk.classList.add(cls);
}

function applyState(payload: ListeningStatePayload): void {
  const phase = payload.phase;
  if (targetLbl) {
    targetLbl.textContent = payload.target_title?.trim() || "Notes fallback";
  }
  if (typeof payload.first_word_ms === "number") {
    const msg = `1st word ${payload.first_word_ms} ms`;
    if (latLbl) latLbl.textContent = msg;
    if (latLblT) latLblT.textContent = msg;
  }

  const hasWords = Boolean(payload.committed_text?.trim() || payload.pending_word?.trim() || payload.live_text?.trim());
  const effectivePhase = phase === "listening" && hasWords ? "typing" : phase;

  card?.classList.toggle("dn", effectivePhase === "done");

  if (effectivePhase === "error") {
    setMascotClass("err");
    if (stateLbl) stateLbl.textContent = payload.error_title || "Microphone error";
    if (errMsgEl) {
      errMsgEl.hidden = false;
      errMsgEl.textContent = payload.error_message || "Windows has no microphone access for Pokey.";
    }
    if (wvWrap) wvWrap.hidden = true;
    if (txWrap) txWrap.hidden = true;
    if (ftListen) ftListen.hidden = true;
    if (ftTyping) ftTyping.hidden = true;
    if (ftError) ftError.hidden = false;
    if (ftDone) ftDone.hidden = true;
    return;
  }

  if (errMsgEl) errMsgEl.hidden = true;

  if (effectivePhase === "done") {
    setMascotClass("ok");
    const count = payload.word_count ?? 0;
    if (stateLbl) stateLbl.textContent = count > 0 ? `Typed ${count} words` : "Done";
    if (wvWrap) wvWrap.hidden = false;
    if (txWrap) txWrap.hidden = true;
    if (ftListen) ftListen.hidden = true;
    if (ftTyping) ftTyping.hidden = true;
    if (ftError) ftError.hidden = true;
    if (ftDone) ftDone.hidden = false;
    updateWaveform(0, true);
    return;
  }

  setMascotClass("listen");
  if (effectivePhase === "typing") {
    if (stateLbl) stateLbl.textContent = "Typing live";
    if (wvWrap) wvWrap.hidden = true;
    if (txWrap) txWrap.hidden = false;
    if (ftListen) ftListen.hidden = true;
    if (ftTyping) ftTyping.hidden = false;
    if (ftError) ftError.hidden = true;
    if (ftDone) ftDone.hidden = true;
    const comm = payload.committed_text?.trim() ?? "";
    const pend = payload.pending_word?.trim() ?? payload.live_text?.trim() ?? "";
    if (committedEl) committedEl.textContent = comm ? `${comm} ` : "";
    if (pendingEl) pendingEl.textContent = pend;
    return;
  }

  // listening or transcribing
  if (stateLbl) {
    stateLbl.textContent =
      effectivePhase === "transcribing"
        ? "Transcribing..."
        : payload.status_hint?.trim() || "Listening";
  }
  if (wvWrap) wvWrap.hidden = false;
  if (txWrap) txWrap.hidden = true;
  if (ftListen) ftListen.hidden = false;
  if (ftTyping) ftTyping.hidden = true;
  if (ftError) ftError.hidden = true;
  if (ftDone) ftDone.hidden = true;
  updateWaveform(payload.mic_rms, false);
}

document.getElementById("stop-btn")?.addEventListener("click", () => {
  void invoke("stop_dictation");
});

document.getElementById("open-settings-btn")?.addEventListener("click", () => {
  void invoke("open_settings");
  void invoke("cancel_dictation");
});

document.getElementById("retry-btn")?.addEventListener("click", () => {
  void invoke("retry_dictation");
});

document.getElementById("undo-btn")?.addEventListener("click", () => {
  void invoke("undo_last_dictation");
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    card?.classList.remove("on");
    card?.classList.add("closing");
    setTimeout(() => {
      void invoke("cancel_dictation");
    }, 180);
  }
});

void listen<ListeningStatePayload>("listening:state", (e) => {
  applyState(e.payload);
});

void listen<PlacementPayload>("listening:placement", (e) => {
  applyPlacement(e.payload);
});

void listen("listening:closing", () => {
  card?.classList.remove("on");
  card?.classList.add("closing");
});

void invoke<ListeningStatePayload>("listening_ready").then(applyState);

// WebView2 WebRTC mic capture (nus-companion pattern: reliable AGC/NS + device choice).
let micStream: MediaStream | null = null;
let audioCtx: AudioContext | null = null;
let micNode: MediaStreamAudioSourceNode | null = null;
let procNode: ScriptProcessorNode | null = null;
let micStopped = false;

function stopWebMic(): void {
  micStopped = true;
  if (procNode) {
    procNode.onaudioprocess = null;
    procNode.disconnect();
    procNode = null;
  }
  if (micNode) {
    micNode.disconnect();
    micNode = null;
  }
  if (audioCtx) {
    void audioCtx.close().catch(() => {});
    audioCtx = null;
  }
  if (micStream) {
    micStream.getTracks().forEach((t) => t.stop());
    micStream = null;
  }
}

function downsampleTo16k(input: Float32Array, srcRate: number): number[] {
  if (srcRate === 16000) {
    return Array.from(input);
  }
  const ratio = srcRate / 16000;
  const outLen = Math.round(input.length / ratio);
  const out: number[] = new Array(outLen);
  for (let i = 0; i < outLen; i += 1) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const s0 = input[idx] ?? 0;
    const s1 = input[idx + 1] ?? s0;
    out[i] = s0 + (s1 - s0) * frac;
  }
  return out;
}

async function startWebMic(): Promise<void> {
  try {
    const deviceId = await invoke<string>("get_mic_device_id").catch(() => "");
    const audioConstraints: MediaTrackConstraints = {
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
      channelCount: 1,
    };
    if (deviceId) {
      audioConstraints.deviceId = { exact: deviceId };
    }
    try {
      micStream = await navigator.mediaDevices.getUserMedia({ audio: audioConstraints });
    } catch {
      if (!deviceId) throw new Error("Could not open default microphone.");
      micStream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
      });
    }
    if (micStopped) {
      stopWebMic();
      return;
    }
    audioCtx = new AudioContext();
    if (audioCtx.state === "suspended") {
      await audioCtx.resume();
    }
    micNode = audioCtx.createMediaStreamSource(micStream);
    procNode = audioCtx.createScriptProcessor(2048, 1, 1);
    const sink = audioCtx.createGain();
    sink.gain.value = 0;
    let pcmAcc: number[] = [];
    const srcRate = audioCtx.sampleRate;
    procNode.onaudioprocess = (ev) => {
      if (micStopped) return;
      const ch = ev.inputBuffer.getChannelData(0);
      let sum = 0;
      for (let i = 0; i < ch.length; i += 1) {
        sum += ch[i] * ch[i];
      }
      const rms = Math.sqrt(sum / Math.max(1, ch.length));
      updateWaveform(rms, false);
      const resampled = downsampleTo16k(ch, srcRate);
      pcmAcc.push(...resampled);
      if (pcmAcc.length >= 1280) {
        const batch = pcmAcc;
        pcmAcc = [];
        void invoke("push_dictation_pcm", { samples: batch, rms });
      }
    };
    micNode.connect(procNode);
    procNode.connect(sink);
    sink.connect(audioCtx.destination);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    const title = /NotAllowed|Permission/i.test(msg) ? "Mic blocked" : "Microphone error";
    void invoke("dictation_mic_error", { title, message: msg });
  }
}

window.addEventListener("beforeunload", stopWebMic);
void listen("listening:closing", stopWebMic);
void startWebMic();
