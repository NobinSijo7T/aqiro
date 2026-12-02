use crate::provider::{
    AiError, AiModelInfo, AiProvider, AiRequest, AiStreamEvent, CancellationToken,
    ConnectionTestResult, build_http_client,
};
use aqiro_core::AiProviderKind;
use futures_util::StreamExt;
use serde::Deserialize;
use std::future::Future;
use std::pin::Pin;
use tokio::sync::mpsc;
use url::Url;

pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";

#[derive(Clone)]
pub struct OllamaProvider {
    client: reqwest::Client,
    base_url: String,
}

impl OllamaProvider {
    pub fn new(server_url: &str, timeout_secs: u64) -> Result<Self, AiError> {
        let client = build_http_client(timeout_secs)?;
        Self::with_client(client, server_url)
    }

    pub fn with_client(client: reqwest::Client, server_url: &str) -> Result<Self, AiError> {
        let normalized = validate_ollama_url(server_url)?;
        Ok(Self {
            client,
            base_url: normalized,
        })
    }
}

pub fn validate_ollama_url(raw: &str) -> Result<String, AiError> {
    let trimmed = raw.trim();
    let candidate = if trimmed.is_empty() {
        DEFAULT_OLLAMA_URL
    } else {
        trimmed
    };
    let parsed = Url::parse(candidate).map_err(|e| AiError::InvalidUrl(e.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AiError::InvalidUrl(
            "Ollama URL must use http:// or https:// with a valid host".to_string(),
        ));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

#[derive(Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaTagModel>,
}

#[derive(Deserialize)]
struct OllamaTagModel {
    name: String,
    #[serde(default)]
    details: Option<OllamaModelDetails>,
}

#[derive(Deserialize)]
struct OllamaModelDetails {
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    quantization_level: Option<String>,
}

#[derive(Deserialize)]
struct OllamaChatChunk {
    #[serde(default)]
    message: Option<OllamaChatMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct OllamaChatMessage {
    #[serde(default)]
    content: String,
}

impl AiProvider for OllamaProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::Ollama
    }

    fn list_models<'a>(
        &'a self,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<AiModelInfo>, AiError>> + Send + 'a>> {
        Box::pin(async move {
            let url = format!("{}/api/tags", self.base_url);
            let resp = tokio::select! {
                _ = cancel.cancelled() => return Err(AiError::Cancelled),
                res = self.client.get(&url).send() => {
                    res.map_err(|e| AiError::ServiceUnavailable(format!(
                        "Ollama is unreachable at {}. Start Ollama or verify the server URL ({e}).",
                        self.base_url
                    )))?
                }
            };

            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|e| AiError::NetworkUnavailable(e.to_string()))?;

            if !status.is_success() {
                return Err(AiError::ServiceUnavailable(format!(
                    "Ollama returned {status}: {}",
                    body.trim()
                )));
            }

            let parsed: OllamaTagsResponse = serde_json::from_str(&body)
                .map_err(|e| AiError::Other(format!("failed to parse Ollama model list: {e}")))?;

            let mut models: Vec<AiModelInfo> = parsed
                .models
                .into_iter()
                .map(|m| {
                    let meta = match m.details {
                        Some(d) => match (d.parameter_size, d.quantization_level) {
                            (Some(sz), Some(q)) => format!(" ({sz}, {q})"),
                            (Some(sz), None) => format!(" ({sz})"),
                            _ => String::new(),
                        },
                        None => String::new(),
                    };
                    AiModelInfo {
                        provider: AiProviderKind::Ollama,
                        display_name: format!("{}{}", m.name, meta),
                        id: m.name,
                        context_window: None,
                        supports_chat: true,
                        available: true,
                    }
                })
                .collect();

            models.sort_by(|a, b| a.id.cmp(&b.id));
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
                "Connected to Ollama, but no local models are installed. Pull one with `ollama pull llama3.2`.".to_string()
            } else {
                format!("Connected to Ollama ({} local models found).", models.len())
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
            if req.model.trim().is_empty() {
                let _ = tx.send(AiStreamEvent::Error(AiError::ModelNotFound {
                    provider: "Ollama".to_string(),
                    model: "<none selected>".to_string(),
                }));
                return;
            }

            let url = format!("{}/api/chat", self.base_url);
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
                "stream": req.stream,
                "options": {
                    "num_predict": req.max_tokens.max(64),
                }
            });

            let resp = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = tx.send(AiStreamEvent::Cancelled);
                    return;
                }
                res = self.client.post(&url).json(&payload).send() => match res {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send(AiStreamEvent::Error(AiError::ServiceUnavailable(format!(
                            "Ollama is unavailable at {} ({e}).",
                            self.base_url
                        ))));
                        return;
                    }
                }
            };

            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                let err = if status == reqwest::StatusCode::NOT_FOUND
                    || body.to_ascii_lowercase().contains("not found")
                {
                    AiError::ModelNotFound {
                        provider: "Ollama".to_string(),
                        model: req.model.clone(),
                    }
                } else {
                    AiError::ServiceUnavailable(format!(
                        "Ollama returned {status}: {}",
                        body.trim()
                    ))
                };
                let _ = tx.send(AiStreamEvent::Error(err));
                return;
            }

            if !req.stream {
                let body = tokio::select! {
                    _ = cancel.cancelled() => {
                        let _ = tx.send(AiStreamEvent::Cancelled);
                        return;
                    }
                    b = resp.text() => match b {
                        Ok(t) => t,
                        Err(e) => {
                            let _ = tx.send(AiStreamEvent::Error(AiError::NetworkUnavailable(e.to_string())));
                            return;
                        }
                    }
                };
                let parsed: OllamaChatChunk = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = tx.send(AiStreamEvent::Error(AiError::Other(format!(
                            "failed to parse Ollama response: {e}"
                        ))));
                        return;
                    }
                };
                if let Some(err) = parsed.error {
                    let _ = tx.send(AiStreamEvent::Error(AiError::Other(err)));
                    return;
                }
                let full_text = parsed.message.map(|m| m.content).unwrap_or_default();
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
                            e.to_string(),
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
                    if let Ok(chunk) = serde_json::from_str::<OllamaChatChunk>(&line) {
                        if let Some(err) = chunk.error {
                            let _ = tx.send(AiStreamEvent::Error(AiError::Other(err)));
                            return;
                        }
                        if let Some(msg) = chunk.message
                            && !msg.content.is_empty()
                        {
                            full_text.push_str(&msg.content);
                            let _ = tx.send(AiStreamEvent::Delta(msg.content));
                        }
                        if chunk.done {
                            let _ = tx.send(AiStreamEvent::Completed {
                                full_text: full_text.clone(),
                            });
                            return;
                        }
                    }
                }
            }

            let _ = tx.send(AiStreamEvent::Completed { full_text });
        })
    }
}
