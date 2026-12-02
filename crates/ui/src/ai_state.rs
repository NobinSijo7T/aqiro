use aqiro_ai::{AiModelInfo, WebCitation};
use aqiro_core::AiProviderKind;

#[derive(Debug, Clone)]
pub struct AiTurn {
    pub question: String,
    pub provider: AiProviderKind,
    pub model: String,
    pub web_grounded: bool,
    pub answer: String,
    pub citations: Vec<WebCitation>,
    pub is_streaming: bool,
    pub is_searching_web: bool,
    pub error: Option<String>,
    pub missing_groq_key: bool,
    pub missing_serpapi_key: bool,
    pub web_search_failed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SecretUiState {
    pub groq_key_present: bool,
    pub groq_key_preview: String,
    pub groq_key_input: String,
    pub groq_key_visible: bool,
    pub groq_status: Option<(bool, String)>,
    pub groq_testing: bool,

    pub ollama_status: Option<(bool, String)>,
    pub ollama_testing: bool,

    pub serpapi_key_present: bool,
    pub serpapi_key_preview: String,
    pub serpapi_key_input: String,
    pub serpapi_key_visible: bool,
    pub serpapi_status: Option<(bool, String)>,
    pub serpapi_testing: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AiRuntimeUiState {
    pub groq_models: Vec<AiModelInfo>,
    pub ollama_models: Vec<AiModelInfo>,
    pub models_loading: bool,
    pub models_error: Option<String>,
    pub turns: Vec<AiTurn>,
}

impl AiRuntimeUiState {
    pub fn models_for(&self, provider: AiProviderKind) -> &[AiModelInfo] {
        match provider {
            AiProviderKind::Groq => &self.groq_models,
            AiProviderKind::Ollama => &self.ollama_models,
        }
    }

    pub fn is_streaming(&self) -> bool {
        self.turns.last().is_some_and(|t| t.is_streaming)
    }
}
