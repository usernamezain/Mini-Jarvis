import { invoke } from "@tauri-apps/api/core";

interface ConfirmCloseInfo {
  app_name: string;
}

const titleEl = document.getElementById("confirm-title") as HTMLHeadingElement;
const descEl = document.getElementById("confirm-desc") as HTMLParagraphElement;
const allowLbl = document.getElementById("always-label") as HTMLSpanElement;
const alwaysChk = document.getElementById("always-allow") as HTMLInputElement;

document.getElementById("confirm-btn")?.addEventListener("click", () => {
  void invoke("confirm_close_app", { alwaysAllow: alwaysChk.checked });
});

document.getElementById("cancel-btn")?.addEventListener("click", () => {
  void invoke("cancel_close_app");
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    void invoke("cancel_close_app");
  }
});

void invoke<ConfirmCloseInfo | null>("confirm_ready").then((info) => {
  if (info) {
    titleEl.textContent = `Close ${info.app_name}?`;
    descEl.textContent = `Gracefully close ${info.app_name} (WM_CLOSE)?`;
    allowLbl.textContent = `Always allow closing ${info.app_name}`;
  }
});
