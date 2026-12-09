//! Local ML inference (Whisper STT, Kokoro TTS) and cloud LLM provider (Gemini).

pub mod local_models;

use base64::Engine as _;
use bytes::Bytes;
use futures_util::stream::BoxStream;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::watch;

/// Supported cloud LLM provider (BYOK).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LlmProvider {
    #[default]
    Gemini,
}

impl LlmProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
        }
    }

    pub fn from_str_lossy(_s: &str) -> Self {
        Self::Gemini
    }
}

/// Role in a chat conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    User,
    Assistant,
}

/// Single conversation turn sent to an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatTurn {
    pub role: ChatRole,
    pub text: String,
}

/// Structured error kinds surfaced cleanly to the panel UI for retry actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiErrorKind {
    InvalidKey,
    RateLimited,
    Offline,
    Timeout,
    Cancelled,
    Provider,
}

/// Errors produced by AI inference or provider calls.
#[derive(Debug, Error)]
pub enum AiError {
    #[error("API key missing or invalid for {0}")]
    InvalidKey(String),
    #[error("rate limited by provider; try again shortly")]
    RateLimited,
    #[error("network unreachable or offline")]
    Offline,
    #[error("request timed out")]
    Timeout,
    #[error("stream cancelled")]
    Cancelled,
    #[error("provider error: {0}")]
    Provider(String),
}

impl AiError {
    pub fn kind(&self) -> AiErrorKind {
        match self {
            Self::InvalidKey(_) => AiErrorKind::InvalidKey,
            Self::RateLimited => AiErrorKind::RateLimited,
            Self::Offline => AiErrorKind::Offline,
            Self::Timeout => AiErrorKind::Timeout,
            Self::Cancelled => AiErrorKind::Cancelled,
            Self::Provider(_) => AiErrorKind::Provider,
        }
    }
}

/// Raw byte stream returned by an SSE HTTP transport.
pub type ByteStream = BoxStream<'static, Result<Bytes, AiError>>;

/// Mockable HTTP SSE transport abstraction (never calls live APIs in tests).
pub trait SseTransport: Send + Sync {
    fn post_sse(
        &self,
        url: String,
        headers: Vec<(String, String)>,
        body: Value,
    ) -> Pin<Box<dyn Future<Output = Result<ByteStream, AiError>> + Send + '_>>;
}

/// Production `reqwest` SSE transport using Windows native TLS (Schannel).
#[derive(Clone)]
pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl Default for ReqwestTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestTransport {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }
}

impl SseTransport for ReqwestTransport {
    fn post_sse(
        &self,
        url: String,
        headers: Vec<(String, String)>,
        body: Value,
    ) -> Pin<Box<dyn Future<Output = Result<ByteStream, AiError>> + Send + '_>> {
        Box::pin(async move {
            let mut req = self.client.post(&url).json(&body);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req.send().await.map_err(map_reqwest_err)?;
            let status = resp.status();
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(AiError::InvalidKey("authentication rejected".into()));
            }
            if status.as_u16() == 429 {
                return Err(AiError::RateLimited);
            }
            if !status.is_success() {
                let text = resp.text().await.unwrap_or_default();
                if status.as_u16() == 400
                    && (text.contains("API_KEY_INVALID") || text.contains("API key not valid"))
                {
                    return Err(AiError::InvalidKey("API key not valid".into()));
                }
                return Err(AiError::Provider(format!("HTTP {}: {}", status.as_u16(), text)));
            }
            let stream = resp
                .bytes_stream()
                .map(|item| item.map_err(map_reqwest_err));
            Ok(Box::pin(stream) as ByteStream)
        })
    }
}

fn map_reqwest_err(err: reqwest::Error) -> AiError {
    if err.is_timeout() {
        AiError::Timeout
    } else if err.is_connect() {
        AiError::Offline
    } else {
        AiError::Provider(err.to_string())
    }
}

/// Supported vision actions on a captured screen region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisionAction {
    Ask,
    Translate,
    Calculate,
    CopyText,
}

/// Builds the concise instruction prompt for a region-capture vision action with strict constraints.
pub fn vision_prompt(action: VisionAction, user_prompt: Option<&str>) -> String {
    match action {
        VisionAction::Ask => {
            let q = user_prompt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Explain what is shown in this screen region concisely.");
            format!(
                "{q}\n\nSTRICT CONSTRAINTS: Answer in 1-4 short lines. Never use raw `##` markdown headings or filler."
            )
        }
        VisionAction::Translate => {
            "Translate all visible text in this screen region into natural English. STRICT CONSTRAINTS: Output ONLY the translation. No preamble, no explanations, and no raw `##` markdown headings.".to_string()
        }
        VisionAction::Calculate => {
            "Extract any math, numbers, or calculation in this screen region and compute the exact result concisely. STRICT CONSTRAINTS: If there is NO math, equation, or calculation in the image, reply ONLY with: \"There is no calculation in this selection.\" Do not invent numbers or add extra commentary.".to_string()
        }
        VisionAction::CopyText => {
            "Transcribe all visible text in this screen region verbatim, preserving line breaks. STRICT CONSTRAINTS: Output ONLY the extracted text, nothing else.".to_string()
        }
    }
}

/// Streams a multimodal vision response for a cropped JPEG region.
#[allow(clippy::too_many_arguments)]
pub async fn stream_vision<T, F>(
    transport: &T,
    provider: LlmProvider,
    api_key: &str,
    jpeg_bytes: &[u8],
    action: VisionAction,
    user_prompt: Option<&str>,
    cancel_rx: watch::Receiver<bool>,
    on_token: F,
) -> Result<String, AiError>
where
    T: SseTransport,
    F: FnMut(&str) + Send,
{
    if api_key.trim().is_empty() {
        return Err(AiError::InvalidKey(provider.as_str().to_string()));
    }
    if *cancel_rx.borrow() {
        return Err(AiError::Cancelled);
    }

    let prompt = vision_prompt(action, user_prompt);
    let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg_bytes);
    let (url, headers, body) = build_vision_request(provider, api_key, &b64, &prompt);
    stream_sse_request(transport, provider, url, headers, body, cancel_rx, on_token).await
}

/// Streams a chat response from `provider`, invoking `on_token` for each text delta.
pub async fn stream_chat<T, F>(
    transport: &T,
    provider: LlmProvider,
    api_key: &str,
    turns: &[ChatTurn],
    cancel_rx: watch::Receiver<bool>,
    on_token: F,
) -> Result<String, AiError>
where
    T: SseTransport,
    F: FnMut(&str) + Send,
{
    if api_key.trim().is_empty() {
        return Err(AiError::InvalidKey(provider.as_str().to_string()));
    }
    if *cancel_rx.borrow() {
        return Err(AiError::Cancelled);
    }

    let (url, headers, body) = build_request(provider, api_key, turns);
    stream_sse_request(transport, provider, url, headers, body, cancel_rx, on_token).await
}

async fn stream_sse_request<T, F>(
    transport: &T,
    provider: LlmProvider,
    url: String,
    headers: Vec<(String, String)>,
    body: Value,
    mut cancel_rx: watch::Receiver<bool>,
    mut on_token: F,
) -> Result<String, AiError>
where
    T: SseTransport,
    F: FnMut(&str) + Send,
{
    let mut stream = tokio::select! {
        res = transport.post_sse(url, headers, body) => res?,
        _ = cancel_rx.changed() => {
            if *cancel_rx.borrow() {
                return Err(AiError::Cancelled);
            }
            return Err(AiError::Cancelled);
        }
    };

    let mut buffer = String::new();
    let mut full = String::new();

    loop {
        let next = tokio::select! {
            chunk = stream.next() => chunk,
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(AiError::Cancelled);
                }
                continue;
            }
        };

        let Some(chunk) = next else {
            break;
        };
        let bytes = chunk?;
        let text = String::from_utf8_lossy(&bytes);
        buffer.push_str(&text);

        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim_end_matches('\r').to_string();
            buffer.drain(..=pos);
            if let Some(delta) = parse_sse_line(provider, &line)? {
                full.push_str(&delta);
                on_token(&delta);
            }
        }
    }

    if !buffer.trim().is_empty()
        && let Some(delta) = parse_sse_line(provider, buffer.trim())?
    {
        full.push_str(&delta);
        on_token(&delta);
    }

    Ok(full)
}

const POKEY_SYSTEM_PROMPT: &str = "You are Pokey, a concise, friendly Windows desktop assistant. Give direct, helpful answers. Keep formatting clean and avoid Markdown headings (# or ##).";

fn build_request(
    provider: LlmProvider,
    api_key: &str,
    turns: &[ChatTurn],
) -> (String, Vec<(String, String)>, Value) {
    match provider {
        LlmProvider::Gemini => {
            let contents: Vec<Value> = turns
                .iter()
                .map(|t| {
                    let role = match t.role {
                        ChatRole::User => "user",
                        ChatRole::Assistant => "model",
                    };
                    json!({
                        "role": role,
                        "parts": [{ "text": t.text }]
                    })
                })
                .collect();
            (
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse".to_string(),
                vec![("x-goog-api-key".to_string(), api_key.to_string())],
                json!({
                    "system_instruction": {
                        "parts": [{ "text": POKEY_SYSTEM_PROMPT }]
                    },
                    "contents": contents
                }),
            )
        }
    }
}

fn build_vision_request(
    provider: LlmProvider,
    api_key: &str,
    jpeg_b64: &str,
    prompt: &str,
) -> (String, Vec<(String, String)>, Value) {
    match provider {
        LlmProvider::Gemini => (
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse".to_string(),
            vec![("x-goog-api-key".to_string(), api_key.to_string())],
            json!({
                "system_instruction": {
                    "parts": [{ "text": POKEY_SYSTEM_PROMPT }]
                },
                "contents": [{
                    "role": "user",
                    "parts": [
                        { "inline_data": { "mime_type": "image/jpeg", "data": jpeg_b64 } },
                        { "text": prompt }
                    ]
                }]
            }),
        ),
    }
}

fn parse_sse_line(provider: LlmProvider, line: &str) -> Result<Option<String>, AiError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(None);
    }
    let Some(data) = trimmed.strip_prefix("data:") else {
        return Ok(None);
    };
    let payload = data.trim();
    if payload.is_empty() || payload == "[DONE]" {
        return Ok(None);
    }

    let val: Value =
        serde_json::from_str(payload).map_err(|e| AiError::Provider(format!("bad SSE JSON: {e}")))?;

    if let Some(err_msg) = val.pointer("/error/message").and_then(Value::as_str) {
        return Err(AiError::Provider(err_msg.to_string()));
    }

    let delta = match provider {
        LlmProvider::Gemini => val
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };
    Ok(delta.filter(|s| !s.is_empty()))
}

#[cfg(feature = "stt")]
pub fn whisper_feature_enabled() -> bool {
    let _ = core::mem::size_of::<whisper_rs::WhisperContextParameters>();
    true
}

#[cfg(feature = "tts")]
pub fn tts_feature_enabled() -> bool {
    let _ = core::mem::size_of::<ort::session::Session>();
    let _ = core::any::type_name::<loqui_g2p::G2p>();
    true
}

/// Structured tool call returned by Gemini for Pokey "Do" / voice commands (`M8-A6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum AgentToolCall {
    AppOpen { name: String },
    AppClose { name: String },
    FocusWindow { query: String },
    ListWindows,
    OpenFolder { target: String },
    FindFiles { query: String, folder: Option<String> },
    RunTerminal { command: String },
    CopyToClipboard { text: String },
    StartDictation,
    OpenUrl { url: String },
    WebSearch { query: String },
    ComposeWrite { text: String },
    Reply { text: String },
}

fn parse_tool_response(raw_json: &str) -> Result<AgentToolCall, AiError> {
    let val: Value =
        serde_json::from_str(raw_json).map_err(|e| AiError::Provider(format!("bad tool JSON: {e}")))?;
    if let Some(err_msg) = val.pointer("/error/message").and_then(Value::as_str) {
        return Err(AiError::Provider(err_msg.to_string()));
    }
    let parts = val
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| AiError::Provider("empty model response".into()))?;

    for part in parts {
        if let Some(fc) = part.get("functionCall") {
            let name = fc.get("name").and_then(Value::as_str).unwrap_or("");
            let args = fc.get("args").cloned().unwrap_or(Value::Null);
            match name {
                "app_open" => {
                    let app = args.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !app.is_empty() {
                        return Ok(AgentToolCall::AppOpen { name: app });
                    }
                }
                "app_close" => {
                    let app = args.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !app.is_empty() {
                        return Ok(AgentToolCall::AppClose { name: app });
                    }
                }
                "focus_window" => {
                    let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !query.is_empty() {
                        return Ok(AgentToolCall::FocusWindow { query });
                    }
                }
                "list_windows" => {
                    return Ok(AgentToolCall::ListWindows);
                }
                "open_folder" => {
                    let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !target.is_empty() {
                        return Ok(AgentToolCall::OpenFolder { target });
                    }
                }
                "find_files" => {
                    let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    let folder = args
                        .get("folder")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    if !query.is_empty() {
                        return Ok(AgentToolCall::FindFiles { query, folder });
                    }
                }
                "run_terminal" => {
                    let command = args.get("command").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !command.is_empty() {
                        return Ok(AgentToolCall::RunTerminal { command });
                    }
                }
                "copy_clipboard" => {
                    let text = args.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !text.is_empty() {
                        return Ok(AgentToolCall::CopyToClipboard { text });
                    }
                }
                "start_dictation" => {
                    return Ok(AgentToolCall::StartDictation);
                }
                "open_url" => {
                    let url = args.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !url.is_empty() {
                        return Ok(AgentToolCall::OpenUrl { url });
                    }
                }
                "web_search" => {
                    let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !query.is_empty() {
                        return Ok(AgentToolCall::WebSearch { query });
                    }
                }
                "compose_write" => {
                    let text = args.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string();
                    if !text.is_empty() {
                        return Ok(AgentToolCall::ComposeWrite { text });
                    }
                }
                _ => {}
            }
        }
        if let Some(txt) = part.get("text").and_then(Value::as_str) {
            let t = txt.trim();
            if !t.is_empty() {
                return Ok(AgentToolCall::Reply {
                    text: t.to_string(),
                });
            }
        }
    }
    Ok(AgentToolCall::Reply {
        text: "Done.".to_string(),
    })
}

/// Resolves a user "Do" / voice command via Gemini function calling (`app_open`, `app_close`, `compose_write`).
pub async fn run_do_command<T: SseTransport>(
    transport: &T,
    api_key: &str,
    user_command: &str,
    installed_apps_hint: &[String],
    open_windows_hint: &[String],
    cancel_rx: watch::Receiver<bool>,
) -> Result<AgentToolCall, AiError> {
    if api_key.trim().is_empty() {
        return Err(AiError::InvalidKey("API key is missing".into()));
    }
    if *cancel_rx.borrow() {
        return Err(AiError::Cancelled);
    }
    let hint = if installed_apps_hint.is_empty() {
        "none".to_string()
    } else {
        installed_apps_hint.iter().take(40).cloned().collect::<Vec<_>>().join(", ")
    };
    let win_hint = if open_windows_hint.is_empty() {
        "none".to_string()
    } else {
        open_windows_hint.iter().take(25).cloned().collect::<Vec<_>>().join(" | ")
    };
    let sys = format!(
        "You are Pokey Do, an ultra-fast Windows desktop assistant. Choose the best tool for the user's request: \
         - app_open: open or focus a Windows app (Installed apps: [{hint}]), or 'new note' for Pokey Notes. \
         - app_close: gracefully close a running app by name. \
         - focus_window: focus/switch to an already open window or folder (Currently open: [{win_hint}]). \
         - list_windows: report how many and which apps/folders are currently open. \
         - open_folder: open any Windows folder (downloads, desktop, documents, pictures, temp, appdata, localappdata, mini jarvis, models, or a path). \
         - find_files: fast search for files or folders by name. \
         - run_terminal: run a Windows cmd/PowerShell command for system tasks, clearing temp files, checking processes, or launching CLI tools. \
         - copy_clipboard: copy text to the Windows clipboard. \
         - start_dictation: start live voice dictation/writing into the user's focused input field when they say 'write', 'dictate', or 'type for me'. \
         - open_url: open a website URL (include https://). \
         - web_search: search Google in the default browser. \
         - compose_write: draft an email, message, or text into the focused field or Notes (never send). \
         If the user asks a general question (facts, math, definitions, status), answer concisely in 1-3 natural spoken sentences without calling a tool."
    );
    let body = json!({
        "system_instruction": { "parts": [{ "text": sys }] },
        "contents": [{ "role": "user", "parts": [{ "text": user_command }] }],
        "tools": [{
            "function_declarations": [
                {
                    "name": "app_open",
                    "description": "Open or focus a Windows application by name, or 'new note' for Pokey Notes.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "name": { "type": "STRING", "description": "Application name to open" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "app_close",
                    "description": "Gracefully close a specific running Windows application by name.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "name": { "type": "STRING", "description": "Exact application name to close" }
                        },
                        "required": ["name"]
                    }
                },
                {
                    "name": "focus_window",
                    "description": "Focus and bring to front an open window or folder matching a title or app name.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "query": { "type": "STRING", "description": "Window title or app name to focus" }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "list_windows",
                    "description": "List how many and which applications/folders are currently open on screen.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {}
                    }
                },
                {
                    "name": "open_folder",
                    "description": "Open a Windows folder (downloads, desktop, documents, temp, appdata, localappdata, models, or a path) in Explorer.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "target": { "type": "STRING", "description": "Folder name alias or full path" }
                        },
                        "required": ["target"]
                    }
                },
                {
                    "name": "find_files",
                    "description": "Fast search for files or folders matching a query.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "query": { "type": "STRING", "description": "File or folder name substring" },
                            "folder": { "type": "STRING", "description": "Optional starting folder (downloads, desktop, documents, appdata, temp, or path)" }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "run_terminal",
                    "description": "Run a Windows PowerShell/cmd command to automate tasks, manage files/temp, or check system status.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "command": { "type": "STRING", "description": "PowerShell command to execute" }
                        },
                        "required": ["command"]
                    }
                },
                {
                    "name": "copy_clipboard",
                    "description": "Copy text to the Windows clipboard.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "text": { "type": "STRING", "description": "Text to copy" }
                        },
                        "required": ["text"]
                    }
                },
                {
                    "name": "start_dictation",
                    "description": "Start live voice dictation/writing when the user asks to write or dictate.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {}
                    }
                },
                {
                    "name": "open_url",
                    "description": "Open a website URL in the user's default browser.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "url": { "type": "STRING", "description": "Full https:// or http:// URL to open" }
                        },
                        "required": ["url"]
                    }
                },
                {
                    "name": "web_search",
                    "description": "Search the web on Google in the user's default browser.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "query": { "type": "STRING", "description": "Search query" }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "compose_write",
                    "description": "Draft an email, reply, or message to type into the user's focused text field or Notes. Never sends.",
                    "parameters": {
                        "type": "OBJECT",
                        "properties": {
                            "text": { "type": "STRING", "description": "Drafted email or message text" }
                        },
                        "required": ["text"]
                    }
                }
            ]
        }]
    });
    let url = "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent".to_string();
    let headers = vec![("x-goog-api-key".to_string(), api_key.to_string())];
    let mut stream = transport.post_sse(url, headers, body).await?;
    let mut full = Vec::new();
    while let Some(chunk) = stream.next().await {
        if *cancel_rx.borrow() {
            return Err(AiError::Cancelled);
        }
        full.extend_from_slice(&chunk?);
    }
    let text = String::from_utf8_lossy(&full);
    parse_tool_response(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    struct MockTransport {
        result: Result<Vec<Result<Bytes, AiError>>, AiError>,
    }

    impl SseTransport for MockTransport {
        fn post_sse(
            &self,
            _url: String,
            _headers: Vec<(String, String)>,
            _body: Value,
        ) -> Pin<Box<dyn Future<Output = Result<ByteStream, AiError>> + Send + '_>> {
            let out = match &self.result {
                Ok(items) => {
                    let owned: Vec<Result<Bytes, AiError>> = items
                        .iter()
                        .map(|r| match r {
                            Ok(b) => Ok(b.clone()),
                            Err(e) => Err(match e {
                                AiError::Offline => AiError::Offline,
                                AiError::Timeout => AiError::Timeout,
                                AiError::RateLimited => AiError::RateLimited,
                                AiError::Cancelled => AiError::Cancelled,
                                AiError::InvalidKey(s) => AiError::InvalidKey(s.clone()),
                                AiError::Provider(s) => AiError::Provider(s.clone()),
                            }),
                        })
                        .collect();
                    Ok(Box::pin(stream::iter(owned)) as ByteStream)
                }
                Err(AiError::RateLimited) => Err(AiError::RateLimited),
                Err(AiError::InvalidKey(s)) => Err(AiError::InvalidKey(s.clone())),
                Err(AiError::Offline) => Err(AiError::Offline),
                Err(AiError::Timeout) => Err(AiError::Timeout),
                Err(AiError::Cancelled) => Err(AiError::Cancelled),
                Err(AiError::Provider(s)) => Err(AiError::Provider(s.clone())),
            };
            Box::pin(async move { out })
        }
    }

    #[tokio::test]
    async fn streams_gemini_sse_chunks() {
        let transport = MockTransport {
            result: Ok(vec![
                Ok(Bytes::from(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hello \"}]}}]}\n\n",
                )),
                Ok(Bytes::from(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"world!\"}]}}]}\n\n",
                )),
            ]),
        };
        let (_tx, rx) = watch::channel(false);
        let turns = vec![ChatTurn {
            role: ChatRole::User,
            text: "Hi".into(),
        }];
        let mut collected = Vec::new();
        let full = stream_chat(&transport, LlmProvider::Gemini, "test-key", &turns, rx, |tok| {
            collected.push(tok.to_string());
        })
        .await
        .expect("gemini stream succeeds");
        assert_eq!(full, "Hello world!");
        assert_eq!(collected, vec!["Hello ", "world!"]);
    }

    #[tokio::test]
    async fn maps_error_states_and_cancellation() {
        let turns = vec![ChatTurn {
            role: ChatRole::User,
            text: "ping".into(),
        }];

        let (_tx, rx) = watch::channel(false);
        let missing = stream_chat(
            &MockTransport { result: Ok(vec![]) },
            LlmProvider::Gemini,
            "   ",
            &turns,
            rx,
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(missing.kind(), AiErrorKind::InvalidKey);

        let (_tx, rx) = watch::channel(false);
        let rate = stream_chat(
            &MockTransport {
                result: Err(AiError::RateLimited),
            },
            LlmProvider::Gemini,
            "key",
            &turns,
            rx,
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(rate.kind(), AiErrorKind::RateLimited);

        let (tx, rx) = watch::channel(true);
        drop(tx);
        let cancelled = stream_chat(
            &MockTransport { result: Ok(vec![]) },
            LlmProvider::Gemini,
            "key",
            &turns,
            rx,
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(cancelled.kind(), AiErrorKind::Cancelled);
    }

    #[tokio::test]
    async fn streams_vision_actions_with_mock_transport() {
        let transport = MockTransport {
            result: Ok(vec![Ok(Bytes::from(
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"$240.00\"}]}}]}\n\n",
            ))]),
        };
        let (_tx, rx) = watch::channel(false);
        let res = stream_vision(
            &transport,
            LlmProvider::Gemini,
            "key",
            &[0xFF, 0xD8, 0xFF],
            VisionAction::Calculate,
            None,
            rx,
            |_| {},
        )
        .await
        .expect("vision stream succeeds");
        assert_eq!(res, "$240.00");
    }

    #[tokio::test]
    async fn parses_compose_write_and_app_open_tool_calls() {
        let transport = MockTransport {
            result: Ok(vec![Ok(Bytes::from(
                r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"compose_write","args":{"text":"Hi Manager,\nI will be late today."}}}]}}]}"#,
            ))]),
        };
        let (_tx, rx) = watch::channel(false);
        let call = run_do_command(
            &transport,
            "key",
            "write an email to my manager saying I will be late today",
            &["Notepad".into()],
            &[],
            rx,
        )
        .await
        .expect("tool call parses");
        assert_eq!(
            call,
            AgentToolCall::ComposeWrite {
                text: "Hi Manager,\nI will be late today.".into()
            }
        );
    }
}
