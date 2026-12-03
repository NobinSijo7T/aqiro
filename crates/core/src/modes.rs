use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    #[default]
    Default,
    SearchEngine,
    Ai,
    Clipboard,
}

impl SearchMode {
    pub const ALL: [Self; 4] = [Self::Default, Self::SearchEngine, Self::Ai, Self::Clipboard];

    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::SearchEngine,
            Self::SearchEngine => Self::Ai,
            Self::Ai => Self::Clipboard,
            Self::Clipboard => Self::Default,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Default => Self::Clipboard,
            Self::SearchEngine => Self::Default,
            Self::Ai => Self::SearchEngine,
            Self::Clipboard => Self::Ai,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Default => 0,
            Self::SearchEngine => 1,
            Self::Ai => 2,
            Self::Clipboard => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default Search",
            Self::SearchEngine => "Search Engine",
            Self::Ai => "AI Mode",
            Self::Clipboard => "Clipboard",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Default => "DEFAULT",
            Self::SearchEngine => "WEB",
            Self::Ai => "AI",
            Self::Clipboard => "CLIPBOARD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchEngine {
    #[default]
    Google,
    Brave,
    DuckDuckGo,
    Bing,
}

impl WebSearchEngine {
    pub const ALL: [Self; 4] = [Self::Google, Self::Brave, Self::DuckDuckGo, Self::Bing];

    pub fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Brave => "brave",
            Self::DuckDuckGo => "duckduckgo",
            Self::Bing => "bing",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Brave => "Brave Search",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
        }
    }

    pub fn logo_asset_path(self) -> &'static str {
        match self {
            Self::Google => "assets/logo/search_engines/google.svg",
            Self::Brave => "assets/logo/search_engines/brave.png",
            Self::DuckDuckGo => "assets/logo/search_engines/duck_duck_go.svg",
            Self::Bing => "assets/logo/search_engines/bing.svg",
        }
    }

    pub fn base_search_url(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/search",
            Self::Brave => "https://search.brave.com/search",
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Bing => "https://www.bing.com/search",
        }
    }

    pub fn normalize_query(raw: &str) -> String {
        raw.trim().to_string()
    }

    pub fn build_search_url(self, raw_query: &str) -> Option<String> {
        let normalized = Self::normalize_query(raw_query);
        if normalized.is_empty() {
            return None;
        }
        Url::parse_with_params(self.base_search_url(), &[("q", normalized.as_str())])
            .ok()
            .map(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    #[default]
    Groq,
    Ollama,
}

impl AiProviderKind {
    pub const ALL: [Self; 2] = [Self::Groq, Self::Ollama];

    pub fn id(self) -> &'static str {
        match self {
            Self::Groq => "groq",
            Self::Ollama => "ollama",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Groq => "Groq Cloud",
            Self::Ollama => "Ollama Local",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WebSearchModeConfig {
    pub default_engine: WebSearchEngine,
    pub enabled_engines: Vec<WebSearchEngine>,
}

impl Default for WebSearchModeConfig {
    fn default() -> Self {
        Self {
            default_engine: WebSearchEngine::Google,
            enabled_engines: WebSearchEngine::ALL.to_vec(),
        }
    }
}

impl WebSearchModeConfig {
    pub fn is_enabled(&self, engine: WebSearchEngine) -> bool {
        self.enabled_engines.contains(&engine)
    }

    pub fn set_default_engine(&mut self, engine: WebSearchEngine) {
        self.default_engine = engine;
        if !self.enabled_engines.contains(&engine) {
            self.enabled_engines.push(engine);
        }
    }

    pub fn toggle_engine(&mut self, engine: WebSearchEngine, enabled: bool) {
        if enabled {
            if !self.enabled_engines.contains(&engine) {
                self.enabled_engines.push(engine);
            }
        } else if self.enabled_engines.len() > 1 {
            self.enabled_engines.retain(|e| *e != engine);
            if self.default_engine == engine {
                self.default_engine = self.enabled_engines[0];
            }
        }
    }

    pub fn active_engines(&self) -> Vec<WebSearchEngine> {
        let active: Vec<WebSearchEngine> = WebSearchEngine::ALL
            .iter()
            .copied()
            .filter(|e| self.enabled_engines.contains(e))
            .collect();
        if active.is_empty() {
            vec![self.default_engine]
        } else {
            active
        }
    }
}

pub const DEFAULT_GROQ_MODEL: &str = "llama-3.3-70b-versatile";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GroqConfig {
    pub preferred_model: Option<String>,
}

impl Default for GroqConfig {
    fn default() -> Self {
        Self {
            preferred_model: Some(DEFAULT_GROQ_MODEL.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OllamaConfig {
    pub server_url: String,
    pub preferred_model: Option<String>,
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            server_url: "http://localhost:11434".to_string(),
            preferred_model: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WebGroundingConfig {
    pub enabled_by_default: bool,
    pub max_results: usize,
    pub show_citations: bool,
    pub context_char_limit: usize,
}

impl Default for WebGroundingConfig {
    fn default() -> Self {
        Self {
            enabled_by_default: false,
            max_results: 5,
            show_citations: true,
            context_char_limit: 6000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub provider: AiProviderKind,
    pub groq: GroqConfig,
    pub ollama: OllamaConfig,
    pub web_grounding: WebGroundingConfig,
    pub streaming: bool,
    pub max_tokens: u32,
    pub timeout_secs: u64,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: AiProviderKind::Groq,
            groq: GroqConfig::default(),
            ollama: OllamaConfig::default(),
            web_grounding: WebGroundingConfig::default(),
            streaming: true,
            max_tokens: 1024,
            timeout_secs: 60,
        }
    }
}

impl AiConfig {
    pub fn active_model(&self) -> Option<&str> {
        match self.provider {
            AiProviderKind::Groq => self.groq.preferred_model.as_deref(),
            AiProviderKind::Ollama => self.ollama.preferred_model.as_deref(),
        }
    }

    pub fn set_active_model(&mut self, model: Option<String>) {
        match self.provider {
            AiProviderKind::Groq => self.groq.preferred_model = model,
            AiProviderKind::Ollama => self.ollama.preferred_model = model,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_mode_cycles_forward_and_backward() {
        assert_eq!(SearchMode::Default.next(), SearchMode::SearchEngine);
        assert_eq!(SearchMode::SearchEngine.next(), SearchMode::Ai);
        assert_eq!(SearchMode::Ai.next(), SearchMode::Clipboard);
        assert_eq!(SearchMode::Clipboard.next(), SearchMode::Default);

        assert_eq!(SearchMode::Default.prev(), SearchMode::Clipboard);
        assert_eq!(SearchMode::Clipboard.prev(), SearchMode::Ai);
        assert_eq!(SearchMode::Ai.prev(), SearchMode::SearchEngine);
        assert_eq!(SearchMode::SearchEngine.prev(), SearchMode::Default);
    }

    #[test]
    fn builds_encoded_urls_for_all_engines() {
        assert_eq!(WebSearchEngine::Google.build_search_url("   "), None);

        let g = WebSearchEngine::Google
            .build_search_url("rust ownership & traits")
            .expect("google url");
        assert_eq!(
            g,
            "https://www.google.com/search?q=rust+ownership+%26+traits"
        );

        let b = WebSearchEngine::Brave
            .build_search_url("日本語 \"egui\" https://example.com?a=1&b=2")
            .expect("brave url");
        assert!(b.starts_with("https://search.brave.com/search?q="));
        let parsed = Url::parse(&b).expect("valid url");
        let q_param = parsed
            .query_pairs()
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned())
            .expect("q param");
        assert_eq!(q_param, "日本語 \"egui\" https://example.com?a=1&b=2");

        let d = WebSearchEngine::DuckDuckGo
            .build_search_url("C++ #1")
            .expect("ddg url");
        assert_eq!(d, "https://duckduckgo.com/?q=C%2B%2B+%231");

        let bing = WebSearchEngine::Bing
            .build_search_url("test query")
            .expect("bing url");
        assert_eq!(bing, "https://www.bing.com/search?q=test+query");
    }
}
