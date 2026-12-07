import { invoke } from "@tauri-apps/api/core";

type VisionAction = "ask" | "translate" | "calculate" | "copy_text" | "recapture";

interface OverlayBounds {
  width: number;
  height: number;
}

const bg = document.getElementById("bg") as HTMLImageElement | null;
const sel = document.getElementById("sel") as HTMLDivElement | null;
const dm = document.getElementById("dm") as HTMLSpanElement | null;
const tb = document.getElementById("tb") as HTMLDivElement | null;
const askForm = document.getElementById("ask-form") as HTMLFormElement | null;
const askIn = document.getElementById("ask-in") as HTMLInputElement | null;

let physW = window.innerWidth;
let physH = window.innerHeight;
let dragStart: { x: number; y: number } | null = null;
let rect = { x: 0, y: 0, w: 0, h: 0 };

if (bg) {
  bg.src = "http://capture.localhost/screen.bmp?t=" + Date.now();
}

void invoke<OverlayBounds>("get_overlay_bounds").then((b) => {
  physW = b.width;
  physH = b.height;
});

function placeToolbar(x: number, y: number, w: number, h: number): void {
  if (!tb) return;
  const tw = tb.offsetWidth || 320;
  const th = tb.offsetHeight || 50;
  const W = window.innerWidth;
  const H = window.innerHeight;
  const up = y + h + th + 16 > H && y > th + 16;
  const left = Math.min(Math.max(x + w / 2 - tw / 2, 10), Math.max(10, W - tw - 10));
  const top = up ? Math.max(10, y - th - 12) : Math.min(H - th - 10, y + h + 12);
  const tail = Math.min(Math.max(x + w / 2 - left, 18), Math.max(18, tw - 18));
  tb.classList.toggle("up", up);
  tb.style.left = `${left}px`;
  tb.style.top = `${top}px`;
  tb.style.setProperty("--tx", `${tail}px`);
  tb.style.setProperty("--ox", `${tail}px`);
}

function updateSelection(x: number, y: number, w: number, h: number): void {
  rect = { x, y, w, h };
  if (!sel || !dm || !tb) return;
  sel.hidden = false;
  document.body.classList.add("has-sel");
  Object.assign(sel.style, {
    left: `${x}px`,
    top: `${y}px`,
    width: `${w}px`,
    height: `${h}px`,
  });
  const scaleX = physW / Math.max(1, window.innerWidth);
  const scaleY = physH / Math.max(1, window.innerHeight);
  dm.textContent = `${Math.round(w * scaleX)} × ${Math.round(h * scaleY)}`;

  const flipUp = y + h + 66 > window.innerHeight && y > 66;
  const alignRight = x > window.innerWidth / 2;
  placeToolbar(x, y, w, h);
  askForm?.classList.toggle("up", flipUp);
  askForm?.classList.toggle("rt", alignRight);
}

function submitAction(action: VisionAction, prompt: string | null): void {
  const scaleX = physW / Math.max(1, window.innerWidth);
  const scaleY = physH / Math.max(1, window.innerHeight);
  void invoke("submit_region_action", {
    x: Math.round(rect.x * scaleX),
    y: Math.round(rect.y * scaleY),
    w: Math.max(1, Math.round(rect.w * scaleX)),
    h: Math.max(1, Math.round(rect.h * scaleY)),
    action,
    prompt,
  });
}

window.addEventListener("pointerdown", (e) => {
  const target = e.target as HTMLElement | null;
  if (target?.closest("#tb") || target?.closest("#ask-form")) return;
  dragStart = { x: e.clientX, y: e.clientY };
  tb?.classList.remove("on");
  if (askForm) askForm.hidden = true;
  updateSelection(e.clientX, e.clientY, 1, 1);
});

window.addEventListener("pointermove", (e) => {
  if (!dragStart) return;
  const x = Math.min(e.clientX, dragStart.x);
  const y = Math.min(e.clientY, dragStart.y);
  const w = Math.abs(e.clientX - dragStart.x);
  const h = Math.abs(e.clientY - dragStart.y);
  updateSelection(x, y, w, h);
});

window.addEventListener("pointerup", () => {
  if (!dragStart) return;
  dragStart = null;
  if (rect.w > 16 && rect.h > 16) {
    tb?.classList.add("on");
  }
});

document.querySelectorAll<HTMLButtonElement>("#tb button").forEach((btn) => {
  btn.addEventListener("click", () => {
    const act = btn.dataset.act as VisionAction | undefined;
    if (!act) return;
    if (act === "recapture") {
      tb?.classList.remove("on");
      if (askForm) askForm.hidden = true;
      if (sel) sel.hidden = true;
      document.body.classList.remove("has-sel");
      rect = { x: 0, y: 0, w: 0, h: 0 };
      return;
    }
    if (act === "ask") {
      if (tb) tb.classList.remove("on");
      if (askForm) {
        askForm.hidden = false;
        askIn?.focus();
      }
      return;
    }
    submitAction(act, null);
  });
});

askForm?.addEventListener("submit", (e) => {
  e.preventDefault();
  submitAction("ask", askIn?.value.trim() || null);
});

window.focus();

document.addEventListener(
  "keydown",
  (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      void invoke("cancel_region_capture");
    }
  },
  { capture: true }
);
