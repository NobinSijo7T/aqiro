use crate::provider::{
    AiError, AiModelInfo, AiProvider, AiRequest, AiStreamEvent, CancellationToken, ChatMessage,
    ChatRole,
};
use crate::serpapi::{SerpApiClient, build_grounded_system_prompt};
use aqiro_core::AiProviderKind;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const DEFAULT_MODEL_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Clone)]
struct CachedModels {
    fetched_at: Instant,
    models: Vec<AiModelInfo>,
}

#[derive(Clone, Default)]
pub struct ModelCache {
    entries: Arc<Mutex<HashMap<(AiProviderKind, String), CachedModels>>>,
}

impl ModelCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, provider: AiProviderKind, scope: &str) -> Option<Vec<AiModelInfo>> {
        let guard = self.entries.lock().expect("model cache poisoned");
        let entry = guard.get(&(provider, scope.to_string()))?;
        if entry.fetched_at.elapsed() <= DEFAULT_MODEL_CACHE_TTL {
            Some(entry.models.clone())
        } else {
            None
        }
    }

    pub fn insert(&self, provider: AiProviderKind, scope: &str, models: Vec<AiModelInfo>) {
        let mut guard = self.entries.lock().expect("model cache poisoned");
        guard.insert(
            (provider, scope.to_string()),
            CachedModels {
                fetched_at: Instant::now(),
                models,
            },
        );
    }

    pub fn invalidate(&self, provider: AiProviderKind) {
        let mut guard = self.entries.lock().expect("model cache poisoned");
        guard.retain(|(p, _), _| *p != provider);
    }
}

pub struct AiOrchestrator;

impl AiOrchestrator {
    pub async fn run_chat(
        provider: Arc<dyn AiProvider>,
        serpapi: Option<SerpApiClient>,
        mut req: AiRequest,
        max_web_results: usize,
        context_char_limit: usize,
        tx: mpsc::UnboundedSender<AiStreamEvent>,
        cancel: CancellationToken,
    ) {
        let _ = tx.send(AiStreamEvent::Started {
            provider: provider.kind(),
            model: req.model.clone(),
        });

        if req.web_search {
            let Some(serp) = serpapi else {
                let _ = tx.send(AiStreamEvent::Error(AiError::MissingSerpApiKey));
                return;
            };

            let search_query = req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == ChatRole::User)
                .map(|m| m.content.as_str())
                .unwrap_or("");

            if search_query.trim().is_empty() {
                let _ = tx.send(AiStreamEvent::Error(AiError::Other(
                    "Enter a question before running AI web search.".to_string(),
                )));
                return;
            }

            let _ = tx.send(AiStreamEvent::WebSearchStarted);
            let citations = match serp.search(search_query, max_web_results, &cancel).await {
                Ok(c) => c,
                Err(AiError::Cancelled) => {
                    let _ = tx.send(AiStreamEvent::Cancelled);
                    return;
                }
                Err(err) => {
                    let _ = tx.send(AiStreamEvent::Error(err));
                    return;
                }
            };

            let _ = tx.send(AiStreamEvent::Citations(citations.clone()));
            let sys_prompt = build_grounded_system_prompt(&citations, context_char_limit);
            req.messages.insert(
                0,
                ChatMessage {
                    role: ChatRole::System,
                    content: sys_prompt,
                },
            );
        } else if !req.messages.iter().any(|m| m.role == ChatRole::System) {
            req.messages.insert(
                0,
                ChatMessage {
                    role: ChatRole::System,
                    content: "You are AQIRO's helpful, concise desktop AI assistant. Format explanations clearly with Markdown and fenced code blocks when useful.".to_string(),
                },
            );
        }

        provider.generate_chat(req, tx, cancel).await;
    }
}
