//! Local ML inference (Whisper STT, Kokoro TTS) and cloud LLM providers (Gemini, Groq).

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

/// Supported cloud LLM providers (BYOK).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LlmProvider {
    #[default]
    Gemini,
    Groq,
}

impl LlmProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Groq => "groq",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "groq" => Self::Groq,
            _ => Self::Gemini,
        }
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

/// Streams a chat response from `provider`, invoking `on_token` for each text delta.
pub async fn stream_chat<T, F>(
    transport: &T,
    provider: LlmProvider,
    api_key: &str,
    turns: &[ChatTurn],
    mut cancel_rx: watch::Receiver<bool>,
    mut on_token: F,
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
                json!({ "contents": contents }),
            )
        }
        LlmProvider::Groq => {
            let messages: Vec<Value> = turns
                .iter()
                .map(|t| {
                    let role = match t.role {
                        ChatRole::User => "user",
                        ChatRole::Assistant => "assistant",
                    };
                    json!({ "role": role, "content": t.text })
                })
                .collect();
            (
                "https://api.groq.com/openai/v1/chat/completions".to_string(),
                vec![("Authorization".to_string(), format!("Bearer {api_key}"))],
                json!({
                    "model": "llama-3.3-70b-versatile",
                    "stream": true,
                    "messages": messages
                }),
            )
        }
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
        LlmProvider::Groq => val
            .pointer("/choices/0/delta/content")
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
    async fn streams_groq_sse_chunks_and_done() {
        let transport = MockTransport {
            result: Ok(vec![
                Ok(Bytes::from(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"43.2\"}}]}\n",
                )),
                Ok(Bytes::from(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"0\"}}]}\ndata: [DONE]\n",
                )),
            ]),
        };
        let (_tx, rx) = watch::channel(false);
        let turns = vec![ChatTurn {
            role: ChatRole::User,
            text: "18% of 240".into(),
        }];
        let full = stream_chat(&transport, LlmProvider::Groq, "gsk-test", &turns, rx, |_| {})
            .await
            .expect("groq stream succeeds");
        assert_eq!(full, "43.20");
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
            LlmProvider::Groq,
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
}
