use crate::provider::{
    AiError, AiModelInfo, AiProvider, AiRequest, AiStreamEvent, CancellationToken,
    ConnectionTestResult, build_http_client, sanitize_secret_text,
};
use aqiro_core::AiProviderKind;
use futures_util::StreamExt;
use serde::Deserialize;
use std::future::Future;
use std::pin::Pin;
use tokio::sync::mpsc;

pub const DEFAULT_GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";

#[derive(Clone)]
pub struct GroqProvider {
    client: reqwest::Client,
    api_key: Option<String>,
    base_url: String,
}

impl GroqProvider {
    pub fn new(api_key: Option<String>, timeout_secs: u64) -> Result<Self, AiError> {
        let client = build_http_client(timeout_secs)?;
        Ok(Self::with_client(client, api_key, None))
    }

    pub fn with_client(
        client: reqwest::Client,
        api_key: Option<String>,
        base_url: Option<String>,
    ) -> Self {
        let base = base_url
            .unwrap_or_else(|| DEFAULT_GROQ_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();
        Self {
            client,
            api_key: api_key.and_then(|k| {
                let t = k.trim().to_string();
                (!t.is_empty()).then_some(t)
            }),
            base_url: base,
        }
    }

    fn require_key(&self) -> Result<&str, AiError> {
        self.api_key
            .as_deref()
            .ok_or_else(|| AiError::MissingProviderKey("Groq".to_string()))
    }
}

fn groq_model_priority(id: &str) -> u8 {
    let lower = id.to_ascii_lowercase();
    if lower == "llama-3.3-70b-versatile" {
        0
    } else if lower.starts_with("openai/gpt-oss-120b") || lower.starts_with("openai/gpt-oss-20b") {
        1
    } else if lower.starts_with("meta-llama/llama-4") || lower == "llama-3.1-8b-instant" {
        2
    } else if lower.contains("llama-3.3") || lower.starts_with("qwen/") {
        3
    } else if lower.starts_with("allam-") {
        9
    } else {
        5
    }
}

pub fn is_chat_completion_model(id: &str, active: Option<bool>) -> bool {
    if active == Some(false) {
        return false;
    }
    let lower = id.to_ascii_lowercase();
    let excluded = [
        "whisper",
        "tts",
        "orpheus",
        "playai",
        "embed",
        "rerank",
        "guard",
        "moderation",
        "prompt-guard",
        "safeguard",
        "compound-mini-audio",
    ];
    !excluded.iter().any(|tok| lower.contains(tok))
}

#[derive(Deserialize)]
struct GroqModelsResponse {
    #[serde(default)]
    data: Vec<GroqModelItem>,
}

#[derive(Deserialize)]
struct GroqModelItem {
    id: String,
    #[serde(default)]
    owned_by: Option<String>,
    #[serde(default)]
    active: Option<bool>,
    #[serde(default)]
    context_window: Option<u32>,
}

#[derive(Deserialize)]
struct GroqErrorEnvelope {
    error: Option<GroqErrorDetail>,
}

#[derive(Deserialize)]
struct GroqErrorDetail {
    message: Option<String>,
    code: Option<String>,
}

#[derive(Deserialize)]
struct GroqChatChunk {
    #[serde(default)]
    choices: Vec<GroqChunkChoice>,
}

#[derive(Deserialize)]
struct GroqChunkChoice {
    delta: Option<GroqDelta>,
    message: Option<GroqDelta>,
}

#[derive(Deserialize)]
struct GroqDelta {
    content: Option<String>,
}

fn parse_groq_error(
    status: reqwest::StatusCode,
    body: &str,
    retry_after: Option<u64>,
    key: &str,
    model: Option<&str>,
) -> AiError {
    let detail = serde_json::from_str::<GroqErrorEnvelope>(body)
        .ok()
        .and_then(|env| env.error);
    let msg = detail
        .as_ref()
        .and_then(|d| d.message.clone())
        .unwrap_or_else(|| body.trim().to_string());
    let code = detail.and_then(|d| d.code).unwrap_or_default();
    let safe_msg = sanitize_secret_text(&msg, Some(key));

    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return AiError::InvalidApiKey("Groq".to_string());
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return AiError::RateLimited {
            provider: "Groq".to_string(),
            retry_after_secs: retry_after,
        };
    }
    if status == reqwest::StatusCode::NOT_FOUND || code == "model_not_found" {
        return AiError::ModelNotFound {
            provider: "Groq".to_string(),
            model: model.unwrap_or("unknown").to_string(),
        };
    }
    if status.is_server_error() {
        return AiError::ServiceUnavailable(format!("Groq service error ({status}): {safe_msg}"));
    }
    AiError::Other(format!("Groq request failed ({status}): {safe_msg}"))
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

impl AiProvider for GroqProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::Groq
    }

    fn list_models<'a>(
        &'a self,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<AiModelInfo>, AiError>> + Send + 'a>> {
        Box::pin(async move {
            let key = self.require_key()?;
            let url = format!("{}/models", self.base_url);

            let resp = tokio::select! {
                _ = cancel.cancelled() => return Err(AiError::Cancelled),
                res = self.client.get(&url).bearer_auth(key).send() => {
                    res.map_err(|e| AiError::NetworkUnavailable(sanitize_secret_text(&e.to_string(), Some(key))))?
                }
            };

            let status = resp.status();
            let retry_after = parse_retry_after(resp.headers());
            let body = resp.text().await.map_err(|e| {
                AiError::NetworkUnavailable(sanitize_secret_text(&e.to_string(), Some(key)))
            })?;

            if !status.is_success() {
                return Err(parse_groq_error(status, &body, retry_after, key, None));
            }

            let parsed: GroqModelsResponse = serde_json::from_str(&body).map_err(|e| {
                AiError::Other(format!("failed to parse Groq models response: {e}"))
            })?;

            let mut models: Vec<AiModelInfo> = parsed
                .data
                .into_iter()
                .filter(|m| is_chat_completion_model(&m.id, m.active))
                .map(|m| {
                    let owner = m.owned_by.as_deref().unwrap_or("");
                    let display_name = match (owner.is_empty(), m.context_window) {
                        (false, Some(ctx)) => format!("{} ({owner}, {}k ctx)", m.id, ctx / 1024),
                        (true, Some(ctx)) => format!("{} ({}k ctx)", m.id, ctx / 1024),
                        (false, None) => format!("{} ({owner})", m.id),
                        (true, None) => m.id.clone(),
                    };
                    AiModelInfo {
                        provider: AiProviderKind::Groq,
                        id: m.id,
                        display_name,
                        context_window: m.context_window,
                        supports_chat: true,
                        available: m.active.unwrap_or(true),
                    }
                })
                .collect();

            models.sort_by(|a, b| {
                groq_model_priority(&a.id)
                    .cmp(&groq_model_priority(&b.id))
                    .then_with(|| a.id.cmp(&b.id))
            });
            Ok(models)
        })
    }

    fn test_connection<'a>(
        &'a self,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<ConnectionTestResult, AiError>> + Send + 'a>> {
        Box::pin(async move {
            let models = self.list_models(cancel).await?;
            let summary = if models.is_empty() {
                "Connected to Groq, but no compatible chat models were returned.".to_string()
            } else {
                format!(
                    "Connected to Groq ({} chat models available).",
                    models.len()
                )
            };
            Ok(ConnectionTestResult { summary, models })
        })
    }

    fn generate_chat<'a>(
        &'a self,
        req: AiRequest,
        tx: mpsc::UnboundedSender<AiStreamEvent>,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let key = match self.require_key() {
                Ok(k) => k.to_string(),
                Err(err) => {
                    let _ = tx.send(AiStreamEvent::Error(err));
                    return;
                }
            };
            if req.model.trim().is_empty() {
                let _ = tx.send(AiStreamEvent::Error(AiError::ModelNotFound {
                    provider: "Groq".to_string(),
                    model: "<none selected>".to_string(),
                }));
                return;
            }

            let url = format!("{}/chat/completions", self.base_url);
            let messages_json: Vec<serde_json::Value> = req
                .messages
                .iter()
                .map(|m| {
                    serde_json::json!({
                        "role": m.role.as_str(),
                        "content": m.content,
                    })
                })
                .collect();

            let payload = serde_json::json!({
                "model": req.model,
                "messages": messages_json,
                "max_completion_tokens": req.max_tokens.max(64),
                "stream": req.stream,
            });

            let mut attempt = 0_u8;
            let resp = loop {
                attempt += 1;
                let send_res = tokio::select! {
                    _ = cancel.cancelled() => {
                        let _ = tx.send(AiStreamEvent::Cancelled);
                        return;
                    }
                    r = self.client.post(&url).bearer_auth(&key).json(&payload).send() => r,
                };

                let resp = match send_res {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send(AiStreamEvent::Error(AiError::NetworkUnavailable(
                            sanitize_secret_text(&e.to_string(), Some(&key)),
                        )));
                        return;
                    }
                };

                let status = resp.status();
                if status.is_success() {
                    break resp;
                }

                let retry_after = parse_retry_after(resp.headers());
                let body = resp.text().await.unwrap_or_default();
                let err = parse_groq_error(status, &body, retry_after, &key, Some(&req.model));
                if matches!(err, AiError::RateLimited { .. }) && attempt == 1 {
                    let wait_secs = retry_after.unwrap_or(1).clamp(1, 3);
                    tokio::select! {
                        _ = cancel.cancelled() => {
                            let _ = tx.send(AiStreamEvent::Cancelled);
                            return;
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_secs(wait_secs)) => continue,
                    }
                }
                let _ = tx.send(AiStreamEvent::Error(err));
                return;
            };

            if !req.stream {
                let body = tokio::select! {
                    _ = cancel.cancelled() => {
                        let _ = tx.send(AiStreamEvent::Cancelled);
                        return;
                    }
                    b = resp.text() => match b {
                        Ok(t) => t,
                        Err(e) => {
                            let _ = tx.send(AiStreamEvent::Error(AiError::NetworkUnavailable(
                                sanitize_secret_text(&e.to_string(), Some(&key)),
                            )));
                            return;
                        }
                    }
                };
                let parsed: GroqChatChunk = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = tx.send(AiStreamEvent::Error(AiError::Other(format!(
                            "failed to parse Groq response: {e}"
                        ))));
                        return;
                    }
                };
                let full_text = parsed
                    .choices
                    .first()
                    .and_then(|c| c.message.as_ref())
                    .and_then(|m| m.content.clone())
                    .unwrap_or_default();
                if !full_text.is_empty() {
                    let _ = tx.send(AiStreamEvent::Delta(full_text.clone()));
                }
                let _ = tx.send(AiStreamEvent::Completed { full_text });
                return;
            }

            let mut stream = resp.bytes_stream();
            let mut line_buf = String::new();
            let mut full_text = String::new();

            loop {
                let next_chunk = tokio::select! {
                    _ = cancel.cancelled() => {
                        let _ = tx.send(AiStreamEvent::Cancelled);
                        return;
                    }
                    c = stream.next() => c,
                };
                let Some(chunk_res) = next_chunk else {
                    break;
                };
                let bytes = match chunk_res {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = tx.send(AiStreamEvent::Error(AiError::NetworkUnavailable(
                            sanitize_secret_text(&e.to_string(), Some(&key)),
                        )));
                        return;
                    }
                };

                line_buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(nl) = line_buf.find('\n') {
                    let line = line_buf[..nl].trim().to_string();
                    line_buf.drain(..=nl);
                    if line.is_empty() {
                        continue;
                    }
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let payload = data.trim();
                    if payload == "[DONE]" {
                        let _ = tx.send(AiStreamEvent::Completed {
                            full_text: full_text.clone(),
                        });
                        return;
                    }
                    if let Ok(parsed) = serde_json::from_str::<GroqChatChunk>(payload)
                        && let Some(delta) = parsed
                            .choices
                            .first()
                            .and_then(|c| c.delta.as_ref())
                            .and_then(|d| d.content.as_deref())
                        && !delta.is_empty()
                    {
                        full_text.push_str(delta);
                        let _ = tx.send(AiStreamEvent::Delta(delta.to_string()));
                    }
                }
            }

            let _ = tx.send(AiStreamEvent::Completed { full_text });
        })
    }
}
