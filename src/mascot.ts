import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const slot = document.getElementById("mas-slot") as HTMLDivElement | null;
const mas = document.getElementById("mas") as HTMLButtonElement | null;
const bub = document.getElementById("bub") as HTMLDivElement | null;

function setSlideOut(open: boolean): void {
  slot?.classList.toggle("out", open);
  bub?.classList.toggle("on", open);
}

function setDockEdge(edge: "left" | "right"): void {
  document.body.classList.toggle("edge-left", edge === "left");
}

mas?.addEventListener("click", () => {
  void invoke("toggle_menu");
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    setSlideOut(false);
  }
});

void listen("mascot:open", () => {
  setSlideOut(true);
});

void listen("mascot:toggle", () => {
  const next = !(slot?.classList.contains("out") ?? false);
  setSlideOut(next);
});

void listen("mascot:dock", () => {
  setSlideOut(false);
});

void listen<boolean>("mascot:listening", (event) => {
  mas?.classList.toggle("listening", Boolean(event.payload));
  setSlideOut(Boolean(event.payload));
});

void listen<"left" | "right">("mascot:dock-edge", (event) => {
  setDockEdge(event.payload);
});

void invoke<"left" | "right">("mascot_ready").then((edge) => {
  setDockEdge(edge);
});
