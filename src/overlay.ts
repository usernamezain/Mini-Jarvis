import { getCurrentWindow } from "@tauri-apps/api/window";

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    void getCurrentWindow().close();
  }
});
