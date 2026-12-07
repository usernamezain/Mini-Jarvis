import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { applyPopupTimings } from "./timings";

void applyPopupTimings();

const card = document.getElementById("do-card") as HTMLElement | null;
const mk = document.getElementById("do-mk") as HTMLElement | null;
const statusEl = document.getElementById("do-status") as HTMLElement | null;
const bodyEl = document.getElementById("do-body") as HTMLDivElement | null;
const form = document.getElementById("do-form") as HTMLFormElement | null;
const input = document.getElementById("do-in") as HTMLInputElement | null;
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

form?.addEventListener("submit", async (e) => {
  e.preventDefault();
  const cmd = input?.value.trim() ?? "";
  if (!cmd) return;
  if (input) input.value = "";
  setMascot("think", "Thinking");
  if (bodyEl) {
    bodyEl.innerHTML = '<i class="sk"></i><i class="sk" style="width:80%"></i><i class="sk" style="width:55%"></i>';
  }
  try {
    const reply = await invoke<string>("execute_do_command", { command: cmd, voiceTriggered: false });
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
});

void listen<{ flipped_up: boolean; tail_x: number }>("do:placement", (event) => {
  if (!card) return;
  card.classList.toggle("up", event.payload.flipped_up);
  card.style.setProperty("--tx", `${event.payload.tail_x}px`);
  card.style.setProperty("--ox", `${event.payload.tail_x}px`);
});

void invoke("do_ready").then(() => input?.focus());
