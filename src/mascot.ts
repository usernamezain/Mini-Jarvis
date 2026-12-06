import { invoke } from "@tauri-apps/api/core";

const btn = document.getElementById("mascot-btn");

btn?.addEventListener("click", () => {
  void invoke("toggle_panel");
});
