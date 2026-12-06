import { listen } from "@tauri-apps/api/event";

interface ToastProgress {
  target: string;
  preview: string;
  pct: number;
}

const targetEl = document.getElementById("target") as HTMLElement | null;
const textEl = document.getElementById("tt") as HTMLElement | null;
const barEl = document.getElementById("tp") as HTMLElement | null;

void listen<ToastProgress>("toast:progress", (event) => {
  if (targetEl) targetEl.textContent = `Typing into ${event.payload.target || "app"}`;
  if (textEl) textEl.textContent = event.payload.preview;
  if (barEl) barEl.style.width = `${Math.min(100, Math.max(0, event.payload.pct))}%`;
});
