import { invoke } from "@tauri-apps/api/core";

const form = document.getElementById("prompt-form") as HTMLFormElement | null;
const input = document.getElementById("prompt-input") as HTMLInputElement | null;
const status = document.getElementById("status");

void invoke<string>("health_check").then((res) => {
  if (status) status.textContent = res;
});

form?.addEventListener("submit", (e) => {
  e.preventDefault();
  if (!input?.value.trim()) return;
  input.value = "";
});
