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

interface KeyStatus {
  gemini_configured: boolean;
  groq_configured: boolean;
}

const segButtons = document.querySelectorAll<HTMLButtonElement>("#seg button");
const segi = document.getElementById("segi") as HTMLElement | null;
const gearBtn = document.getElementById("gear-btn") as HTMLButtonElement | null;
const closeBtn = document.getElementById("close-btn") as HTMLButtonElement | null;
const chatView = document.getElementById("chat-view") as HTMLElement | null;
const resultView = document.getElementById("result-view") as HTMLElement | null;
const resAction = document.getElementById("res-action") as HTMLSpanElement | null;
const resOut = document.getElementById("res-out") as HTMLDivElement | null;
const resBack = document.getElementById("res-back") as HTMLButtonElement | null;
const resCopy = document.getElementById("res-copy") as HTMLButtonElement | null;
const resType = document.getElementById("res-type") as HTMLButtonElement | null;
const settingsView = document.getElementById("settings-view") as HTMLElement | null;
const msgsEl = document.getElementById("msgs") as HTMLDivElement | null;
const form = document.getElementById("prompt-form") as HTMLFormElement | null;
const input = document.getElementById("q") as HTMLInputElement | null;
const sendBtn = document.getElementById("snd") as HTMLButtonElement | null;
const stopBtn = document.getElementById("stop-btn") as HTMLButtonElement | null;
const keyGemini = document.getElementById("key-gemini") as HTMLInputElement | null;
const keyGroq = document.getElementById("key-groq") as HTMLInputElement | null;
const chkGemini = document.getElementById("chk-gemini") as SVGElement | null;
const chkGroq = document.getElementById("chk-groq") as SVGElement | null;
const saveKeysBtn = document.getElementById("save-keys") as HTMLButtonElement | null;
const clearChatBtn = document.getElementById("clear-chat") as HTMLButtonElement | null;
const keyStatusEl = document.getElementById("key-status") as HTMLSpanElement | null;
const dockRightToggle = document.getElementById("dock-right") as HTMLInputElement | null;

let streaming = false;
let messages: ChatMessage[] = [];
let showSettings = false;
let resultCard: ResultCardSnapshot | null = null;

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

function setSettingsOpen(open: boolean): void {
  showSettings = open;
  if (chatView) chatView.hidden = open || resultCard !== null;
  if (resultView) resultView.hidden = open || resultCard === null;
  if (settingsView) settingsView.hidden = !open;
}

function renderResultCard(): void {
  if (!resultView || !resOut || !resAction) return;
  if (!resultCard) {
    setSettingsOpen(showSettings);
    return;
  }
  if (chatView) chatView.hidden = true;
  if (settingsView) settingsView.hidden = true;
  resultView.hidden = false;
  resAction.textContent = resultCard.action.toUpperCase();

  if (resultCard.streaming && !resultCard.text) {
    resOut.innerHTML = '<i class="sk"></i><i class="sk" style="width:70%"></i>';
  } else if (resultCard.error) {
    resOut.textContent = friendlyError(resultCard.error, resultCard.error_message);
  } else {
    resOut.textContent = resultCard.text;
  }
}

function updateKeyChecks(status: KeyStatus): void {
  chkGemini?.toggleAttribute("hidden", !status.gemini_configured);
  chkGroq?.toggleAttribute("hidden", !status.groq_configured);
  if (keyGemini && status.gemini_configured && !keyGemini.value) {
    keyGemini.placeholder = "Gemini key saved (paste to replace)";
  }
  if (keyGroq && status.groq_configured && !keyGroq.value) {
    keyGroq.placeholder = "Groq key saved (paste to replace)";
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
    empty.textContent = "Ask Gemini or Groq anything, or open Settings (gear) to configure your API keys.";
    msgsEl.append(empty);
    return;
  }

  messages.forEach((m, idx) => {
    const bubble = document.createElement("div");
    const isLast = idx === messages.length - 1;
    bubble.className = `m ${m.role === "user" ? "u" : "a"}`;

    if (m.role === "assistant" && streaming && isLast) {
      if (!m.text) {
        bubble.innerHTML = '<span class="dt"><i></i><i></i><i></i></span>';
      } else {
        bubble.classList.add("cr");
        bubble.textContent = m.text;
      }
    } else {
      bubble.textContent = m.text;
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
          setSettingsOpen(true);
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
  updateKeyChecks({
    gemini_configured: snap.gemini_configured,
    groq_configured: snap.groq_configured,
  });
  if (dockRightToggle) {
    dockRightToggle.checked = snap.dock_edge === "right";
  }
  resultCard = snap.result;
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

gearBtn?.addEventListener("click", () => {
  setSettingsOpen(!showSettings);
});

closeBtn?.addEventListener("click", () => {
  void getCurrentWindow().close();
});

stopBtn?.addEventListener("click", () => {
  void invoke("cancel_chat_stream");
});

saveKeysBtn?.addEventListener("click", () => {
  void (async () => {
    let status: KeyStatus | null = null;
    if (keyGemini?.value.trim()) {
      status = await invoke<KeyStatus>("save_api_key", {
        provider: "gemini",
        key: keyGemini.value,
      });
      keyGemini.value = "";
    }
    if (keyGroq?.value.trim()) {
      status = await invoke<KeyStatus>("save_api_key", {
        provider: "groq",
        key: keyGroq.value,
      });
      keyGroq.value = "";
    }
    if (status) {
      updateKeyChecks(status);
      if (keyStatusEl) {
        keyStatusEl.textContent = "Saved";
        setTimeout(() => {
          if (keyStatusEl) keyStatusEl.textContent = "";
        }, 1600);
      }
    }
  })();
});

clearChatBtn?.addEventListener("click", () => {
  void invoke("clear_chat").then(() => {
    messages = [];
    setStreamingUi(false);
    setSettingsOpen(false);
    renderMessages();
  });
});

dockRightToggle?.addEventListener("change", () => {
  const edge = dockRightToggle.checked ? "right" : "left";
  void invoke("set_dock_config", { edge, verticalRatio: null });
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
    if (showSettings) {
      setSettingsOpen(false);
    } else {
      void getCurrentWindow().close();
    }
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
  setSettingsOpen(false);
});

resCopy?.addEventListener("click", () => {
  if (!resultCard?.text) return;
  void invoke("copy_text", { text: resultCard.text }).then(() => {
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
  void invoke("type_text", { text: resultCard.text }).catch((err) => {
    if (resOut) resOut.textContent = `${resultCard?.text}\n\n[Type error: ${String(err)}]`;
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
  setSettingsOpen(true);
});

void rehydrate().then(() =>
  invoke<boolean>("panel_ready").then((openSettings) => {
    if (openSettings) setSettingsOpen(true);
    if (!openSettings) input?.focus();
  })
);
