import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const editor = document.getElementById("editor") as HTMLDivElement;
const statusEl = document.getElementById("notes-status") as HTMLSpanElement;

function insertTextAtEndOrCaret(text: string): void {
  editor.focus();
  const sel = window.getSelection();
  if (sel && sel.rangeCount > 0 && editor.contains(sel.anchorNode)) {
    const range = sel.getRangeAt(0);
    range.deleteContents();
    const node = document.createTextNode(text);
    range.insertNode(node);
    range.setStartAfter(node);
    range.collapse(true);
    sel.removeAllRanges();
    sel.addRange(range);
  } else {
    const prefix = editor.textContent && !editor.textContent.endsWith(" ") ? " " : "";
    editor.textContent = (editor.textContent ?? "") + prefix + text;
  }
  statusEl.textContent = "Inserted dictated text";
}

document.getElementById("close-btn")?.addEventListener("click", () => {
  void invoke("close_notes");
});

document.getElementById("copy-btn")?.addEventListener("click", async () => {
  const txt = editor.textContent ?? "";
  if (!txt) return;
  await invoke("copy_text", { text: txt });
  statusEl.textContent = "Copied";
});

document.getElementById("clear-btn")?.addEventListener("click", () => {
  editor.textContent = "";
  statusEl.textContent = "Cleared";
});

void listen<string>("notes:insert-text", (e) => {
  if (e.payload) {
    insertTextAtEndOrCaret(e.payload);
  }
});

void invoke<string | null>("notes_ready").then((initial) => {
  if (initial) {
    insertTextAtEndOrCaret(initial);
  }
});
