use aqiro_core::AiProviderKind;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;
use tokio::sync::{Notify, mpsc};

#[derive(Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        loop {
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
            if self.is_cancelled() {
                return;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AiError {
    #[error("{0} API key is not configured. Add it in Settings → AI.")]
    MissingProviderKey(String),

    #[error("SerpAPI key is not configured. Add it in Settings → AI → Web Search.")]
    MissingSerpApiKey,

    #[error("{0} API key was rejected (unauthorized). Check your key in Settings.")]
    InvalidApiKey(String),

    #[error("{provider} rate limit reached{}", retry_after_secs.map(|s| format!(" (retry in {s}s)")).unwrap_or_default())]
    RateLimited {
        provider: String,
        retry_after_secs: Option<u64>,
    },

    #[error("SerpAPI search quota exhausted: {0}")]
    QuotaExhausted(String),

    #[error("Model '{model}' is not available on {provider}")]
    ModelNotFound { provider: String, model: String },

    #[error("{0}")]
    ServiceUnavailable(String),

    #[error("Invalid service URL: {0}")]
    InvalidUrl(String),

    #[error("Network request failed: {0}")]
    NetworkUnavailable(String),

    #[error("Request cancelled")]
    Cancelled,

    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModelInfo {
    pub provider: AiProviderKind,
    pub id: String,
    pub display_name: String,
    pub context_window: Option<u32>,
    pub supports_chat: bool,
    pub available: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

impl ChatRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebCitation {
    pub index: usize,
    pub title: String,
    pub url: String,
    pub domain: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct ConnectionTestResult {
    pub summary: String,
    pub models: Vec<AiModelInfo>,
}

#[derive(Debug, Clone)]
pub struct AiRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub stream: bool,
    pub max_tokens: u32,
    pub timeout_secs: u64,
    pub web_search: bool,
}

#[derive(Debug, Clone)]
pub enum AiStreamEvent {
    Started {
        provider: AiProviderKind,
        model: String,
    },
    WebSearchStarted,
    Citations(Vec<WebCitation>),
    Delta(String),
    Completed {
        full_text: String,
    },
    Error(AiError),
    Cancelled,
}

pub trait AiProvider: Send + Sync {
    fn kind(&self) -> AiProviderKind;

    fn list_models<'a>(
        &'a self,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<AiModelInfo>, AiError>> + Send + 'a>>;

    fn test_connection<'a>(
        &'a self,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<ConnectionTestResult, AiError>> + Send + 'a>>;

    fn generate_chat<'a>(
        &'a self,
        req: AiRequest,
        tx: mpsc::UnboundedSender<AiStreamEvent>,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

pub fn sanitize_secret_text(raw: &str, secret: Option<&str>) -> String {
    let mut out = raw.to_string();
    if let Some(s) = secret {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            out = out.replace(trimmed, "[REDACTED]");
        }
    }
    if let Some(idx) = out.find("api_key=") {
        let after = &out[idx + 8..];
        let end = after.find('&').unwrap_or(after.len());
        out.replace_range(idx + 8..idx + 8 + end, "[REDACTED]");
    }
    out
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, AiError> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs.max(5)))
        .connect_timeout(std::time::Duration::from_secs(10))
        .user_agent(concat!("AQIRO/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| AiError::Other(format!("failed to initialize HTTP client: {err}")))
}
