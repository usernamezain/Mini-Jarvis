import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

type Provider = "gemini" | "groq";
type ErrorKind =
  | "invalid_key"
  | "rate_limited"
  | "offline"
  | "timeout"
  | "cancelled"
  | "provider";

interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  error: ErrorKind | null;
  error_message: string | null;
}

interface ResultCardSnapshot {
  action: string;
  text: string;
  streaming: boolean;
  error: ErrorKind | null;
  error_message: string | null;
}

interface PanelSnapshot {
  provider: Provider;
  messages: ChatMessage[];
  streaming: boolean;
  gemini_configured: boolean;
  groq_configured: boolean;
  dock_edge: "left" | "right";
  muted: boolean;
  result: ResultCardSnapshot | null;
}

const segButtons = document.querySelectorAll<HTMLButtonElement>("#seg button");
const segi = document.getElementById("segi") as HTMLElement | null;
const popupRoot = document.getElementById("popup-root") as HTMLElement | null;
const clearChatBtn = document.getElementById("clear-chat") as HTMLButtonElement | null;
const closeBtn = document.getElementById("close-btn") as HTMLButtonElement | null;
const chatView = document.getElementById("chat-view") as HTMLElement | null;
const resultView = document.getElementById("result-view") as HTMLElement | null;
const resAction = document.getElementById("res-action") as HTMLSpanElement | null;
const resOut = document.getElementById("res-out") as HTMLDivElement | null;
const resBack = document.getElementById("res-back") as HTMLButtonElement | null;
const resCopy = document.getElementById("res-copy") as HTMLButtonElement | null;
const resType = document.getElementById("res-type") as HTMLButtonElement | null;
const resSpeak = document.getElementById("res-speak") as HTMLButtonElement | null;
const msgsEl = document.getElementById("msgs") as HTMLDivElement | null;
const form = document.getElementById("prompt-form") as HTMLFormElement | null;
const input = document.getElementById("q") as HTMLInputElement | null;
const sendBtn = document.getElementById("snd") as HTMLButtonElement | null;
const stopBtn = document.getElementById("stop-btn") as HTMLButtonElement | null;

let streaming = false;
let messages: ChatMessage[] = [];
let resultCard: ResultCardSnapshot | null = null;
let popupMode: "ask" | "do" = "ask";

const panelMk = document.getElementById("panel-mk") as HTMLElement | null;
const panelStatus = document.getElementById("panel-status") as HTMLElement | null;

requestAnimationFrame(() => popupRoot?.classList.add("on"));

function setPanelMascot(state: "" | "think" | "speak" | "ok" | "err", statusText?: string): void {
  if (panelMk) {
    panelMk.classList.remove("think", "speak", "ok", "err");
    if (state) panelMk.classList.add(state);
  }
  if (panelStatus && statusText !== undefined) {
    panelStatus.textContent = statusText;
  }
}

function setPopupMode(mode: "ask" | "do"): void {
  popupMode = mode;
  setPanelMascot("", mode === "do" ? "Do" : "Ask");
  if (input) {
    input.placeholder =
      mode === "do"
        ? "Tell Pokey what to do (open/close app, write email)..."
        : "Ask Pokey anything...";
  }
}

function setProviderUi(provider: Provider): void {
  const idx = provider === "groq" ? 1 : 0;
  if (segi) segi.style.transform = `translateX(${idx * 100}%)`;
  segButtons.forEach((btn) => {
    btn.classList.toggle("on", btn.dataset.provider === provider);
  });
}

function setStreamingUi(isStreaming: boolean): void {
  streaming = isStreaming;
  if (sendBtn) sendBtn.hidden = isStreaming;
  if (stopBtn) stopBtn.hidden = !isStreaming;
}

function syncActiveView(): void {
  const showResult = resultCard !== null;
  if (chatView) chatView.hidden = showResult;
  if (resultView) resultView.hidden = !showResult;
}

function closeWithTransition(): void {
  if (popupRoot) {
    popupRoot.classList.remove("on");
    popupRoot.classList.add("closing");
    window.setTimeout(() => {
      void getCurrentWindow().close();
    }, 180);
  } else {
    void getCurrentWindow().close();
  }
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function formatInline(escaped: string): string {
  return escaped
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/\*([^*]+)\*/g, "<em>$1</em>");
}

function renderMarkdownSafe(raw: string): string {
  const clean = raw.replace(/(\*\*|`)[^*`]*$/, "");
  const escaped = escapeHtml(clean);
  const segments = escaped.split(/```(?:[a-zA-Z0-9_-]+)?\n?([\s\S]*?)```/g);
  let html = "";
  for (let i = 0; i < segments.length; i += 1) {
    if (i % 2 === 1) {
      html += `<pre><code>${segments[i].trim()}</code></pre>`;
      continue;
    }
    const lines = segments[i].split(/\r?\n/);
    let inUl = false;
    let inOl = false;
    const closeLists = () => {
      if (inUl) {
        html += "</ul>";
        inUl = false;
      }
      if (inOl) {
        html += "</ol>";
        inOl = false;
      }
    };
    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed) {
        closeLists();
        continue;
      }
      const hMatch = /^#{1,6}\s+(.+)$/.exec(trimmed);
      if (hMatch) {
        closeLists();
        html += `<h4>${formatInline(hMatch[1])}</h4>`;
        continue;
      }
      const ulMatch = /^[-*]\s+(.+)$/.exec(trimmed);
      if (ulMatch) {
        if (inOl) {
          html += "</ol>";
          inOl = false;
        }
        if (!inUl) {
          html += "<ul>";
          inUl = true;
        }
        html += `<li>${formatInline(ulMatch[1])}</li>`;
        continue;
      }
      const olMatch = /^\d+\.\s+(.+)$/.exec(trimmed);
      if (olMatch) {
        if (inUl) {
          html += "</ul>";
          inUl = false;
        }
        if (!inOl) {
          html += "<ol>";
          inOl = true;
        }
        html += `<li>${formatInline(olMatch[1])}</li>`;
        continue;
      }
      closeLists();
      html += `<p>${formatInline(trimmed)}</p>`;
    }
    closeLists();
  }
  return html;
}

function stripMarkdown(raw: string): string {
  return raw
    .replace(/```(?:[a-zA-Z0-9_-]+)?\n?([\s\S]*?)```/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/^[-*]\s+/gm, "• ")
    .trim();
}

function renderResultCard(): void {
  if (!resultView || !resOut || !resAction) return;
  syncActiveView();
  if (!resultCard) return;
  resAction.textContent = resultCard.action.toUpperCase();

  if (resultCard.streaming && !resultCard.text) {
    setPanelMascot("think", "Thinking");
    resOut.innerHTML =
      '<i class="sk" style="margin-top:6px"></i><i class="sk" style="width:80%"></i><i class="sk" style="width:55%"></i>';
  } else if (resultCard.error) {
    setPanelMascot("err", "Error");
    resOut.textContent = friendlyError(resultCard.error, resultCard.error_message);
  } else {
    setPanelMascot(resultCard.streaming ? "speak" : "ok", resultCard.streaming ? "Answering" : "Done");
    resOut.classList.add("md");
    resOut.innerHTML = renderMarkdownSafe(resultCard.text);
  }
}

function friendlyError(kind: ErrorKind, detail: string | null): string {
  switch (kind) {
    case "invalid_key":
      return "API key missing or invalid. Open Settings to add a key.";
    case "rate_limited":
      return "Rate limited by provider. Wait a moment and retry.";
    case "offline":
      return "You appear to be offline.";
    case "timeout":
      return "Request timed out.";
    case "cancelled":
      return "Stream cancelled.";
    default:
      return detail || "Provider error.";
  }
}

function renderMessages(): void {
  if (!msgsEl) return;
  msgsEl.innerHTML = "";
  if (messages.length === 0) {
    const empty = document.createElement("div");
    empty.className = "empty";
    empty.textContent = "Ask Pokey or tell Pokey what to do.";
    msgsEl.append(empty);
    return;
  }

  messages.forEach((m, idx) => {
    const bubble = document.createElement("div");
    const isLast = idx === messages.length - 1;
    bubble.className = `m ${m.role === "user" ? "u" : "a"}`;

    if (m.role === "assistant" && streaming && isLast) {
      if (!m.text) {
        setPanelMascot("think", "Thinking");
        bubble.innerHTML =
          '<i class="sk" style="margin-top:4px"></i><i class="sk" style="width:80%"></i><i class="sk" style="width:55%"></i>';
      } else {
        setPanelMascot("speak", "Answering");
        bubble.classList.add("cr", "md");
        bubble.innerHTML = renderMarkdownSafe(m.text);
      }
    } else if (m.role === "assistant") {
      if (isLast && !m.error) setPanelMascot("ok", "Done");
      bubble.classList.add("md");
      bubble.innerHTML = renderMarkdownSafe(m.text);
    } else {
      bubble.textContent = m.text;
    }

    if (m.role === "assistant" && m.text && !(streaming && isLast) && !m.error) {
      const actions = document.createElement("div");
      actions.className = "ans-actions";

      const typeBtn = document.createElement("button");
      typeBtn.type = "button";
      typeBtn.className = "ans-btn";
      typeBtn.textContent = "Type";
      typeBtn.onclick = () => {
        void invoke("type_text", { text: stripMarkdown(m.text) });
      };

      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "ans-btn";
      copyBtn.textContent = "Copy";
      copyBtn.onclick = () => {
        void invoke("copy_text", { text: stripMarkdown(m.text) }).then(() => {
          copyBtn.textContent = "Copied";
          setTimeout(() => {
            copyBtn.textContent = "Copy";
          }, 1200);
        });
      };

      const speakBtn = document.createElement("button");
      speakBtn.type = "button";
      speakBtn.className = "ans-btn";
      speakBtn.textContent = "Speak";
      speakBtn.title = "Read aloud with Kokoro-82M";
      speakBtn.onclick = () => {
        speakBtn.textContent = "Speaking...";
        void invoke("speak_text", { text: stripMarkdown(m.text) })
          .catch((err) => {
            speakBtn.title = String(err);
          })
          .finally(() => {
            speakBtn.textContent = "Speak";
          });
      };

      actions.append(typeBtn, copyBtn, speakBtn);
      bubble.append(actions);
    }

    if (m.error) {
      bubble.classList.add("err");
      const errRow = document.createElement("div");
      errRow.className = "err-box";
      const msgSpan = document.createElement("span");
      msgSpan.textContent = friendlyError(m.error, m.error_message);
      const retryBtn = document.createElement("button");
      retryBtn.type = "button";
      retryBtn.className = "b";
      retryBtn.textContent = m.error === "invalid_key" ? "Settings" : "Retry";
      retryBtn.onclick = () => {
        if (m.error === "invalid_key") {
          void invoke("open_settings");
        } else {
          void retryLast();
        }
      };
      errRow.append(msgSpan, retryBtn);
      bubble.append(errRow);
    }

    msgsEl.append(bubble);
  });

  msgsEl.scrollTop = msgsEl.scrollHeight;
}

async function retryLast(): Promise<void> {
  const last = messages[messages.length - 1];
  if (last && last.role === "assistant") {
    last.text = "";
    last.error = null;
    last.error_message = null;
  }
  setStreamingUi(true);
  renderMessages();
  try {
    await invoke<number>("retry_last_message");
  } catch (err) {
    setStreamingUi(false);
    if (last) {
      last.error = "provider";
      last.error_message = String(err);
    }
    renderMessages();
  }
}

async function rehydrate(): Promise<void> {
  const snap = await invoke<PanelSnapshot>("get_panel_state");
  setProviderUi(snap.provider);
  setStreamingUi(snap.streaming);
  messages = snap.messages;
  resultCard = snap.result;
  syncActiveView();
  renderMessages();
  if (resultCard) renderResultCard();
}

segButtons.forEach((btn) => {
  btn.addEventListener("click", () => {
    const provider = btn.dataset.provider === "groq" ? "groq" : "gemini";
    setProviderUi(provider);
    void invoke("set_provider", { provider });
  });
});

clearChatBtn?.addEventListener("click", () => {
  void invoke("clear_chat").then(() => {
    messages = [];
    setStreamingUi(false);
    renderMessages();
  });
});

closeBtn?.addEventListener("click", closeWithTransition);

stopBtn?.addEventListener("click", () => {
  void invoke("cancel_chat_stream");
});

form?.addEventListener("submit", (e) => {
  e.preventDefault();
  if (streaming || !input) return;
  const text = input.value.trim();
  if (!text) return;
  input.value = "";

  const tempUser: ChatMessage = {
    id: Date.now(),
    role: "user",
    text,
    error: null,
    error_message: null,
  };
  const tempAssistant: ChatMessage = {
    id: Date.now() + 1,
    role: "assistant",
    text: "",
    error: null,
    error_message: null,
  };
  messages.push(tempUser, tempAssistant);
  setStreamingUi(true);
  renderMessages();

  if (popupMode === "do") {
    void invoke<string>("execute_do_command", { command: text, voiceTriggered: false })
      .then((resText) => {
        setStreamingUi(false);
        tempAssistant.text = resText;
        renderMessages();
      })
      .catch((err) => {
        setStreamingUi(false);
        tempAssistant.error = "provider";
        tempAssistant.error_message = String(err);
        renderMessages();
      });
    return;
  }

  void invoke<number>("send_chat_message", { text })
    .then((realId) => {
      tempAssistant.id = realId;
    })
    .catch((err) => {
      setStreamingUi(false);
      tempAssistant.error = "provider";
      tempAssistant.error_message = String(err);
      renderMessages();
    });
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeWithTransition();
  }
});

void listen<{ id: number; delta: string }>("panel:token", (event) => {
  const target = messages.find((m) => m.id === event.payload.id);
  if (target) {
    target.text += event.payload.delta;
    renderMessages();
  }
});

void listen<number>("panel:done", () => {
  setStreamingUi(false);
  renderMessages();
});

void listen<{ id: number; kind: ErrorKind; message: string }>("panel:error", (event) => {
  setStreamingUi(false);
  const target = messages.find((m) => m.id === event.payload.id);
  if (target) {
    target.error = event.payload.kind;
    target.error_message = event.payload.message;
  }
  renderMessages();
});

resBack?.addEventListener("click", () => {
  resultCard = null;
  void invoke("clear_result_card");
  syncActiveView();
});

resCopy?.addEventListener("click", () => {
  if (!resultCard?.text) return;
  void invoke("copy_text", { text: stripMarkdown(resultCard.text) }).then(() => {
    const span = resCopy.querySelector("span");
    resCopy.classList.add("ok");
    if (span) span.textContent = "Copied";
    setTimeout(() => {
      resCopy.classList.remove("ok");
      if (span) span.textContent = "Copy";
    }, 1400);
  });
});

resType?.addEventListener("click", () => {
  if (!resultCard?.text) return;
  void invoke("type_text", { text: stripMarkdown(resultCard.text) }).catch((err) => {
    if (resOut) resOut.textContent = `${resultCard?.text}\n\n[Type error: ${String(err)}]`;
  });
});

resSpeak?.addEventListener("click", () => {
  if (!resultCard?.text) return;
  void invoke("speak_text", { text: stripMarkdown(resultCard.text) }).catch((err) => {
    if (resOut) resOut.textContent = `${resultCard?.text}\n\n[Speak error: ${String(err)}]`;
  });
});

void listen<{ action: string }>("panel:result-start", (event) => {
  resultCard = {
    action: event.payload.action,
    text: "",
    streaming: true,
    error: null,
    error_message: null,
  };
  renderResultCard();
});

void listen<string>("panel:result-token", (event) => {
  if (!resultCard) return;
  resultCard.text += event.payload;
  renderResultCard();
});

void listen("panel:result-done", () => {
  if (!resultCard) return;
  resultCard.streaming = false;
  renderResultCard();
});

void listen<{ kind: ErrorKind; message: string }>("panel:result-error", (event) => {
  if (!resultCard) return;
  resultCard.streaming = false;
  resultCard.error = event.payload.kind;
  resultCard.error_message = event.payload.message;
  renderResultCard();
});

void listen("panel:open-settings", () => {
  void invoke("open_settings");
});

void listen<"ask" | "do">("panel:mode", (event) => {
  setPopupMode(event.payload === "do" ? "do" : "ask");
});

void listen<{ flipped_up: boolean; tail_x: number }>("panel:placement", (event) => {
  if (!popupRoot) return;
  popupRoot.classList.toggle("up", event.payload.flipped_up);
  popupRoot.style.setProperty("--tx", `${event.payload.tail_x}px`);
  popupRoot.style.setProperty("--ox", `${event.payload.tail_x}px`);
});

void rehydrate().then(() =>
  invoke<boolean>("panel_ready").then(() => {
    input?.focus();
  })
);
