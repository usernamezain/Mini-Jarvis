import { invoke } from "@tauri-apps/api/core";
import { applyPopupTimings } from "./timings";

void applyPopupTimings();

interface ConfirmCloseInfo {
  app_name: string;
}

const card = document.getElementById("confirm-card");
const titleEl = document.getElementById("confirm-title") as HTMLElement;
const descEl = document.getElementById("confirm-desc") as HTMLParagraphElement;
const allowLbl = document.getElementById("always-label") as HTMLSpanElement;
const alwaysChk = document.getElementById("always-allow") as HTMLInputElement;
const confirmBtn = document.getElementById("confirm-btn") as HTMLButtonElement;

requestAnimationFrame(() => card?.classList.add("on"));

function closeWithExit(fn: () => void): void {
  if (!card) {
    fn();
    return;
  }
  card.classList.remove("on");
  card.classList.add("closing");
  setTimeout(fn, 180);
}

confirmBtn?.addEventListener("click", () => {
  closeWithExit(() => {
    void invoke("confirm_close_app", { alwaysAllow: alwaysChk.checked });
  });
});

document.getElementById("cancel-btn")?.addEventListener("click", () => {
  closeWithExit(() => {
    void invoke("cancel_close_app");
  });
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeWithExit(() => {
      void invoke("cancel_close_app");
    });
  }
});

void invoke<ConfirmCloseInfo | null>("confirm_ready").then((info) => {
  if (info) {
    titleEl.textContent = `Close ${info.app_name}?`;
    descEl.textContent = `${info.app_name} gets a normal close request (WM_CLOSE).`;
    allowLbl.textContent = `Always allow closing ${info.app_name}`;
    confirmBtn.textContent = `Close ${info.app_name}`;
  }
});
