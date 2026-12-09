import { getCurrentWindow } from "@tauri-apps/api/window";

const INTERACTIVE_SELECTOR = "button, input, select, textarea, a, [contenteditable='true']";

function ensureResizeStyle(): void {
  if (document.getElementById("mj-rz-style")) return;
  const style = document.createElement("style");
  style.id = "mj-rz-style";
  style.textContent = `
    .mj-rz-grip {
      position: absolute;
      right: 3px;
      bottom: 3px;
      width: 14px;
      height: 14px;
      cursor: nwse-resize;
      z-index: 20;
      opacity: 0.45;
      transition: opacity 150ms ease;
      background: radial-gradient(circle at 10px 10px, var(--mu, #8d8d9b) 1.2px, transparent 1.5px),
                  radial-gradient(circle at 6px 10px, var(--mu, #8d8d9b) 1.2px, transparent 1.5px),
                  radial-gradient(circle at 10px 6px, var(--mu, #8d8d9b) 1.2px, transparent 1.5px);
    }
    .mj-rz-grip:hover {
      opacity: 0.95;
    }
  `;
  document.head.appendChild(style);
}

export function wireWindowDragAndResize(headerSelector: string, containerSelector: string): void {
  const win = getCurrentWindow();
  const header = document.querySelector<HTMLElement>(headerSelector);
  if (header) {
    header.style.cursor = "move";
    header.addEventListener("mousedown", (ev) => {
      if (ev.button !== 0) return;
      const target = ev.target as HTMLElement | null;
      if (target?.closest(INTERACTIVE_SELECTOR)) return;
      void win.startDragging().catch(() => {});
    });
  }

  const container = document.querySelector<HTMLElement>(containerSelector);
  if (container && !container.querySelector(".mj-rz-grip")) {
    ensureResizeStyle();
    if (getComputedStyle(container).position === "static") {
      container.style.position = "relative";
    }
    const grip = document.createElement("span");
    grip.className = "mj-rz-grip";
    grip.title = "Drag to resize";
    grip.setAttribute("aria-hidden", "true");
    grip.addEventListener("mousedown", (ev) => {
      if (ev.button !== 0) return;
      ev.preventDefault();
      ev.stopPropagation();
      void win.startResizeDragging("SouthEast").catch(() => {});
    });
    container.appendChild(grip);
  }
}
