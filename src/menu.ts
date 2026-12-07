import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyPopupTimings } from "./timings";

interface ShortcutSummary {
  dictate_hotkey: string;
  ask_hotkey: string;
  do_hotkey: string;
}

function formatChord(chord: string): string {
  return chord
    .replace(/CommandOrControl/gi, "Ctrl")
    .replace(/Control/gi, "Ctrl");
}

function applyShortcuts(s: ShortcutSummary): void {
  const d = document.getElementById("kbd-dictate");
  const a = document.getElementById("kbd-ask");
  const k = document.getElementById("kbd-do");
  if (d) d.textContent = formatChord(s.dictate_hotkey);
  if (a) a.textContent = formatChord(s.ask_hotkey);
  if (k) k.textContent = formatChord(s.do_hotkey);
}

document.getElementById("act-dictate")?.addEventListener("click", () => {
  void invoke("menu_action", { action: "dictate" });
});
document.getElementById("act-ask")?.addEventListener("click", () => {
  void invoke("menu_action", { action: "ask" });
});
document.getElementById("act-do")?.addEventListener("click", () => {
  void invoke("menu_action", { action: "do" });
});
document.getElementById("act-capture")?.addEventListener("click", () => {
  void invoke("menu_action", { action: "capture" });
});
document.getElementById("act-settings")?.addEventListener("click", () => {
  void invoke("menu_action", { action: "settings" });
});

const menuCard = document.getElementById("menu-card");
void applyPopupTimings().then((t) => {
  requestAnimationFrame(() => menuCard?.classList.add("on"));
  if (t.menu_stay_secs > 0) {
    setTimeout(() => {
      closeWithExit(() => {
        void invoke("close_menu");
      });
    }, t.menu_stay_secs * 1000);
  }
});

function closeWithExit(fn: () => void): void {
  if (!menuCard) {
    fn();
    return;
  }
  menuCard.classList.remove("on");
  menuCard.classList.add("closing");
  setTimeout(fn, 180);
}

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeWithExit(() => {
      void invoke("close_menu");
    });
  }
});

window.addEventListener("blur", () => {
  void invoke("close_menu");
});

void listen<ShortcutSummary>("menu:shortcuts", (e) => {
  applyShortcuts(e.payload);
});

void invoke<ShortcutSummary>("menu_ready").then(applyShortcuts);
