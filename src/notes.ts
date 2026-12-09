import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { wireWindowDragAndResize } from "./window-chrome";

wireWindowDragAndResize(".notes-head", ".notes-shell");

interface NoteEntry {
  id: string;
  title: string;
  html: string;
  updated_at: number;
}

interface NotesBootstrap {
  pending_text: string | null;
  notes: NoteEntry[];
}

const editor = document.getElementById("editor") as HTMLDivElement;
const statusEl = document.getElementById("notes-status") as HTMLSpanElement;
const recentSel = document.getElementById("recent-select") as HTMLSelectElement;
const mirrorBtn = document.getElementById("tb-mirror") as HTMLButtonElement;
const playBtn = document.getElementById("tb-play") as HTMLButtonElement;
const fontSel = document.getElementById("tb-font-family") as HTMLSelectElement;
const undoBtn = document.getElementById("undo-btn") as HTMLButtonElement;

let currentNoteId = `note-${Date.now()}`;
let fontSizePx = 14;
let mirrored = false;
let speaking = false;
let saveTimer: number | null = null;
let undoHtmlSnapshot: string | null = null;

const ALLOWED_TAGS = new Set([
  "B",
  "STRONG",
  "I",
  "EM",
  "U",
  "CODE",
  "PRE",
  "BLOCKQUOTE",
  "UL",
  "OL",
  "LI",
  "P",
  "DIV",
  "BR",
  "SPAN",
]);

function sanitizeHtml(raw: string): string {
  const tpl = document.createElement("template");
  tpl.innerHTML = raw;
  const walk = (node: Node): void => {
    const children = Array.from(node.childNodes);
    for (const child of children) {
      if (child.nodeType === Node.ELEMENT_NODE) {
        const el = child as HTMLElement;
        if (!ALLOWED_TAGS.has(el.tagName)) {
          const text = document.createTextNode(el.textContent ?? "");
          node.replaceChild(text, el);
          continue;
        }
        for (const attr of Array.from(el.attributes)) {
          el.removeAttribute(attr.name);
        }
        walk(el);
      } else if (child.nodeType !== Node.TEXT_NODE) {
        node.removeChild(child);
      }
    }
  };
  walk(tpl.content);
  return tpl.innerHTML;
}

function noteTitleFromEditor(): string {
  const firstLine = (editor.innerText || "")
    .split("\n")
    .map((s) => s.trim())
    .find(Boolean);
  return (firstLine || "Untitled note").slice(0, 42);
}

async function persistNow(): Promise<void> {
  const cleanHtml = sanitizeHtml(editor.innerHTML);
  const title = noteTitleFromEditor();
  try {
    const notes = await invoke<NoteEntry[]>("save_note", {
      id: currentNoteId,
      title,
      html: cleanHtml,
    });
    renderRecentList(notes);
    statusEl.textContent = "Autosaved";
  } catch (err) {
    statusEl.textContent = `Save error: ${String(err)}`;
  }
}

function scheduleSave(): void {
  statusEl.textContent = "Saving...";
  if (saveTimer !== null) {
    window.clearTimeout(saveTimer);
  }
  saveTimer = window.setTimeout(() => {
    saveTimer = null;
    void persistNow();
  }, 240);
}

function renderRecentList(notes: NoteEntry[]): void {
  recentSel.innerHTML = "";
  const list = notes.length > 0 ? notes : [{ id: currentNoteId, title: "Current note", html: "", updated_at: Date.now() }];
  for (const n of list) {
    const opt = document.createElement("option");
    opt.value = n.id;
    opt.textContent = n.title;
    if (n.id === currentNoteId) opt.selected = true;
    recentSel.append(opt);
  }
}

function insertTextAtCaret(text: string): void {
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
    editor.append(document.createTextNode(prefix + text));
  }
  scheduleSave();
  statusEl.textContent = "Inserted dictated text";
}

document.querySelectorAll<HTMLButtonElement>(".tb[data-cmd]").forEach((btn) => {
  btn.addEventListener("click", () => {
    editor.focus();
    const cmd = btn.dataset.cmd;
    if (cmd) {
      document.execCommand(cmd, false);
      scheduleSave();
    }
  });
});

document.getElementById("tb-inline-code")?.addEventListener("click", () => {
  editor.focus();
  const sel = window.getSelection();
  const text = sel?.toString() || "code";
  document.execCommand("insertHTML", false, `<code>${text.replace(/</g, "&lt;")}</code>`);
  scheduleSave();
});

document.getElementById("tb-quote")?.addEventListener("click", () => {
  editor.focus();
  document.execCommand("formatBlock", false, "blockquote");
  scheduleSave();
});

document.getElementById("tb-codeblock")?.addEventListener("click", () => {
  editor.focus();
  const sel = window.getSelection();
  const text = sel?.toString() || "code";
  document.execCommand("insertHTML", false, `<pre>${text.replace(/</g, "&lt;")}</pre>`);
  scheduleSave();
});

document.getElementById("tb-font-minus")?.addEventListener("click", () => {
  fontSizePx = Math.max(11, fontSizePx - 1);
  editor.style.fontSize = `${fontSizePx}px`;
});

document.getElementById("tb-font-plus")?.addEventListener("click", () => {
  fontSizePx = Math.min(26, fontSizePx + 1);
  editor.style.fontSize = `${fontSizePx}px`;
});

fontSel?.addEventListener("change", () => {
  editor.style.fontFamily = fontSel.value;
});

mirrorBtn?.addEventListener("click", () => {
  mirrored = !mirrored;
  editor.classList.toggle("mirrored", mirrored);
  mirrorBtn.classList.toggle("active", mirrored);
  mirrorBtn.setAttribute("aria-pressed", String(mirrored));
});

playBtn?.addEventListener("click", async () => {
  if (speaking) {
    await invoke("stop_speaking");
    speaking = false;
    playBtn.textContent = "▶ Play";
    return;
  }
  const text = (editor.innerText || "").trim();
  if (!text) return;
  speaking = true;
  playBtn.textContent = "■ Stop";
  statusEl.textContent = "Speaking (Kokoro-82M)...";
  try {
    await invoke("speak_text", { text });
    statusEl.textContent = "Autosaved";
  } catch (err) {
    statusEl.textContent = String(err);
  } finally {
    speaking = false;
    playBtn.textContent = "▶ Play";
  }
});

recentSel?.addEventListener("change", async () => {
  const id = recentSel.value;
  const notes = await invoke<NoteEntry[]>("list_notes");
  const found = notes.find((n) => n.id === id);
  if (found) {
    currentNoteId = found.id;
    editor.innerHTML = sanitizeHtml(found.html);
    undoBtn.classList.add("hidden");
  }
});

document.getElementById("new-note-btn")?.addEventListener("click", () => {
  currentNoteId = `note-${Date.now()}`;
  editor.innerHTML = "";
  undoBtn.classList.add("hidden");
  void persistNow();
});

editor.addEventListener("input", scheduleSave);

document.getElementById("copy-rich-btn")?.addEventListener("click", async () => {
  const cleanHtml = sanitizeHtml(editor.innerHTML);
  const plain = editor.innerText ?? "";
  try {
    if (typeof ClipboardItem !== "undefined" && navigator.clipboard?.write) {
      await navigator.clipboard.write([
        new ClipboardItem({
          "text/html": new Blob([cleanHtml], { type: "text/html" }),
          "text/plain": new Blob([plain], { type: "text/plain" }),
        }),
      ]);
      statusEl.textContent = "Copied rich";
      return;
    }
  } catch {
    // fallback below
  }
  await invoke("copy_text", { text: plain });
  statusEl.textContent = "Copied plain";
});

document.getElementById("copy-plain-btn")?.addEventListener("click", async () => {
  const txt = editor.innerText ?? "";
  if (!txt) return;
  await invoke("copy_text", { text: txt });
  statusEl.textContent = "Copied plain";
});

document.getElementById("send-app-btn")?.addEventListener("click", async () => {
  const txt = (editor.innerText ?? "").trim();
  if (!txt) return;
  statusEl.textContent = "Typing into previous app...";
  try {
    await invoke("type_text", { text: txt });
    statusEl.textContent = "Sent to app";
  } catch (err) {
    statusEl.textContent = String(err);
  }
});

document.getElementById("clear-btn")?.addEventListener("click", () => {
  undoHtmlSnapshot = editor.innerHTML;
  editor.innerHTML = "";
  undoBtn.classList.remove("hidden");
  scheduleSave();
});

undoBtn?.addEventListener("click", () => {
  if (undoHtmlSnapshot !== null) {
    editor.innerHTML = sanitizeHtml(undoHtmlSnapshot);
    undoHtmlSnapshot = null;
    undoBtn.classList.add("hidden");
    scheduleSave();
  }
});

document.getElementById("close-btn")?.addEventListener("click", () => {
  void persistNow().finally(() => {
    void invoke("close_notes");
  });
});

void listen<string>("notes:insert-text", (e) => {
  if (e.payload) {
    insertTextAtCaret(e.payload);
  }
});

void invoke<NotesBootstrap>("notes_bootstrap").then((boot) => {
  if (boot.notes.length > 0) {
    currentNoteId = boot.notes[0].id;
    editor.innerHTML = sanitizeHtml(boot.notes[0].html);
  }
  renderRecentList(boot.notes);
  if (boot.pending_text) {
    insertTextAtCaret(boot.pending_text);
  }
});
