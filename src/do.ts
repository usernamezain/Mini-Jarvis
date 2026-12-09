import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { applyPopupTimings } from "./timings";
import { wireWindowDragAndResize } from "./window-chrome";

void applyPopupTimings();
wireWindowDragAndResize(".ph", "#do-card");

const card = document.getElementById("do-card") as HTMLElement | null;
const mk = document.getElementById("do-mk") as HTMLElement | null;
const statusEl = document.getElementById("do-status") as HTMLElement | null;
const bodyEl = document.getElementById("do-body") as HTMLDivElement | null;
const form = document.getElementById("do-form") as HTMLFormElement | null;
const input = document.getElementById("do-in") as HTMLInputElement | null;
const micBtn = document.getElementById("do-mic") as HTMLButtonElement | null;
const closeBtn = document.getElementById("do-close") as HTMLButtonElement | null;

requestAnimationFrame(() => {
  card?.classList.add("on");
  input?.focus();
});

function setMascot(state: "" | "think" | "ok" | "err", label: string): void {
  if (mk) {
    mk.classList.remove("think", "ok", "err");
    if (state) mk.classList.add(state);
  }
  if (statusEl) statusEl.textContent = label;
}

function closeWithExit(): void {
  if (!card) {
    void getCurrentWindow().close();
    return;
  }
  card.classList.remove("on");
  card.classList.add("closing");
  setTimeout(() => {
    void getCurrentWindow().close();
  }, 180);
}

closeBtn?.addEventListener("click", closeWithExit);

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeWithExit();
  }
});

async function submitDoCommand(cmd: string, voiceTriggered: boolean): Promise<void> {
  setMascot("think", "Thinking");
  if (bodyEl) {
    bodyEl.innerHTML = '<i class="sk"></i><i class="sk" style="width:80%"></i><i class="sk" style="width:55%"></i>';
  }
  try {
    const reply = await invoke<string>("execute_do_command", { command: cmd, voiceTriggered });
    setMascot("ok", "Done");
    if (bodyEl) {
      const p = document.createElement("p");
      p.className = "do-result";
      p.textContent = reply;
      bodyEl.innerHTML = "";
      bodyEl.appendChild(p);
    }
  } catch (err) {
    setMascot("err", "Error");
    if (bodyEl) {
      const p = document.createElement("p");
      p.className = "do-result err";
      p.textContent = String(err);
      bodyEl.innerHTML = "";
      bodyEl.appendChild(p);
    }
  }
}

form?.addEventListener("submit", async (e) => {
  e.preventDefault();
  const cmd = input?.value.trim() ?? "";
  if (!cmd) return;
  if (input) input.value = "";
  await submitDoCommand(cmd, false);
});

let doStream: MediaStream | null = null;
let doCtx: AudioContext | null = null;
let doProc: ScriptProcessorNode | null = null;
let doSamples: number[] = [];
let doRecording = false;

function downsample16k(ch: Float32Array, srcRate: number): number[] {
  if (srcRate === 16000) return Array.from(ch);
  const ratio = srcRate / 16000;
  const outLen = Math.round(ch.length / ratio);
  const out: number[] = new Array(outLen);
  for (let i = 0; i < outLen; i += 1) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const s0 = ch[idx] ?? 0;
    const s1 = ch[idx + 1] ?? s0;
    out[i] = s0 + (s1 - s0) * frac;
  }
  return out;
}

async function stopDoVoice(): Promise<void> {
  doRecording = false;
  micBtn?.classList.remove("rec");
  if (doProc) {
    doProc.onaudioprocess = null;
    doProc.disconnect();
    doProc = null;
  }
  if (doCtx) {
    void doCtx.close().catch(() => {});
    doCtx = null;
  }
  if (doStream) {
    doStream.getTracks().forEach((t) => t.stop());
    doStream = null;
  }
  const captured = doSamples;
  doSamples = [];
  if (captured.length < 400) {
    setMascot("", "Ready");
    return;
  }
  setMascot("think", "Transcribing");
  try {
    const text = await invoke<string>("transcribe_audio_snippet", { samples: captured });
    const clean = text.trim();
    if (!clean) {
      setMascot("", "No speech");
      return;
    }
    if (input) input.value = clean;
    await submitDoCommand(clean, true);
    if (input) input.value = "";
  } catch (err) {
    setMascot("err", "Voice error");
    if (bodyEl) {
      const p = document.createElement("p");
      p.className = "do-result err";
      p.textContent = String(err);
      bodyEl.innerHTML = "";
      bodyEl.appendChild(p);
    }
  }
}

micBtn?.addEventListener("click", async () => {
  if (doRecording) {
    await stopDoVoice();
    return;
  }
  try {
    const deviceId = await invoke<string>("get_mic_device_id").catch(() => "");
    const audio: MediaTrackConstraints = {
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
      channelCount: 1,
    };
    if (deviceId) audio.deviceId = { exact: deviceId };
    try {
      doStream = await navigator.mediaDevices.getUserMedia({ audio });
    } catch {
      doStream = await navigator.mediaDevices.getUserMedia({ audio: true });
    }
    doSamples = [];
    doCtx = new AudioContext();
    if (doCtx.state === "suspended") await doCtx.resume();
    const src = doCtx.createMediaStreamSource(doStream);
    doProc = doCtx.createScriptProcessor(2048, 1, 1);
    const sink = doCtx.createGain();
    sink.gain.value = 0;
    const rate = doCtx.sampleRate;
    doProc.onaudioprocess = (ev) => {
      if (!doRecording) return;
      doSamples.push(...downsample16k(ev.inputBuffer.getChannelData(0), rate));
    };
    src.connect(doProc);
    doProc.connect(sink);
    sink.connect(doCtx.destination);
    doRecording = true;
    micBtn.classList.add("rec");
    setMascot("think", "Listening");
  } catch (err) {
    setMascot("err", "Mic error");
    if (bodyEl) {
      const p = document.createElement("p");
      p.className = "do-result err";
      p.textContent = String(err);
      bodyEl.innerHTML = "";
      bodyEl.appendChild(p);
    }
  }
});

void listen<{ flipped_up: boolean; tail_x: number }>("do:placement", (event) => {
  if (!card) return;
  card.classList.toggle("up", event.payload.flipped_up);
  card.style.setProperty("--tx", `${event.payload.tail_x}px`);
  card.style.setProperty("--ox", `${event.payload.tail_x}px`);
});

void invoke("do_ready").then(() => input?.focus());
