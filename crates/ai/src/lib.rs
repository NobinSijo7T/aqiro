pub mod groq;
pub mod ollama;
pub mod orchestrator;
pub mod provider;
pub mod serpapi;

pub use groq::{DEFAULT_GROQ_BASE_URL, GroqProvider, is_chat_completion_model};
pub use ollama::{DEFAULT_OLLAMA_URL, OllamaProvider, validate_ollama_url};
pub use orchestrator::{AiOrchestrator, ModelCache};
pub use provider::{
    AiError, AiModelInfo, AiProvider, AiRequest, AiStreamEvent, CancellationToken, ChatMessage,
    ChatRole, ConnectionTestResult, WebCitation, build_http_client, sanitize_secret_text,
};
pub use serpapi::{
    DEFAULT_SERPAPI_ACCOUNT_URL, DEFAULT_SERPAPI_SEARCH_URL, SerpApiClient,
    build_grounded_system_prompt, parse_serpapi_results,
};
