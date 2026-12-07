import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type MascotState = "idle" | "hover" | "listening" | "thinking" | "speaking" | "success" | "error";

const slot = document.getElementById("mas-slot") as HTMLDivElement | null;
const mas = document.getElementById("mas") as HTMLButtonElement | null;
const bub = document.getElementById("bub") as HTMLDivElement | null;

const ALL_STATES: MascotState[] = [
  "idle",
  "hover",
  "listening",
  "thinking",
  "speaking",
  "success",
  "error",
];

function applyMascotState(next: MascotState): void {
  if (!mas) return;
  for (const s of ALL_STATES) {
    mas.classList.toggle(s, s === next);
  }
  const active = next !== "idle";
  setSlideOut(active);
}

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
  applyMascotState("idle");
});

void listen<boolean>("mascot:listening", (event) => {
  applyMascotState(event.payload ? "listening" : "idle");
});

void listen<boolean>("mascot:wake-armed", (event) => {
  mas?.classList.toggle("wake-armed", Boolean(event.payload));
});

void listen<MascotState>("mascot:state", (event) => {
  applyMascotState(event.payload);
});

void listen<"left" | "right">("mascot:dock-edge", (event) => {
  setDockEdge(event.payload);
});

void invoke<"left" | "right">("mascot_ready").then((edge) => {
  setDockEdge(edge);
});
