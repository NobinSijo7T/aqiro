use aqiro_core::{WebSearchEngine, WebSearchModeConfig};

pub trait WebSearchProvider: Send + Sync {
    fn engine(&self) -> WebSearchEngine;

    fn id(&self) -> &'static str {
        self.engine().id()
    }

    fn display_name(&self) -> &'static str {
        self.engine().display_name()
    }

    fn icon_path(&self) -> &'static str {
        self.engine().logo_asset_path()
    }

    fn normalize_query(&self, raw: &str) -> String {
        WebSearchEngine::normalize_query(raw)
    }

    fn build_url(&self, raw_query: &str) -> Option<String> {
        let normalized = self.normalize_query(raw_query);
        self.engine().build_search_url(&normalized)
    }

    fn is_enabled(&self, config: &WebSearchModeConfig) -> bool {
        config.is_enabled(self.engine())
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GoogleProvider;

impl WebSearchProvider for GoogleProvider {
    fn engine(&self) -> WebSearchEngine {
        WebSearchEngine::Google
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BraveSearchProvider;

impl WebSearchProvider for BraveSearchProvider {
    fn engine(&self) -> WebSearchEngine {
        WebSearchEngine::Brave
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DuckDuckGoProvider;

impl WebSearchProvider for DuckDuckGoProvider {
    fn engine(&self) -> WebSearchEngine {
        WebSearchEngine::DuckDuckGo
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BingProvider;

impl WebSearchProvider for BingProvider {
    fn engine(&self) -> WebSearchEngine {
        WebSearchEngine::Bing
    }
}

pub fn provider_for_engine(engine: WebSearchEngine) -> Box<dyn WebSearchProvider> {
    match engine {
        WebSearchEngine::Google => Box::new(GoogleProvider),
        WebSearchEngine::Brave => Box::new(BraveSearchProvider),
        WebSearchEngine::DuckDuckGo => Box::new(DuckDuckGoProvider),
        WebSearchEngine::Bing => Box::new(BingProvider),
    }
}

pub fn all_web_search_providers() -> Vec<Box<dyn WebSearchProvider>> {
    WebSearchEngine::ALL
        .iter()
        .copied()
        .map(provider_for_engine)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_metadata_and_urls_match_spec() {
        let providers = all_web_search_providers();
        assert_eq!(providers.len(), 4);

        assert_eq!(
            GoogleProvider.build_url("hello world").as_deref(),
            Some("https://www.google.com/search?q=hello+world")
        );
        assert_eq!(
            BraveSearchProvider.build_url("rust lang").as_deref(),
            Some("https://search.brave.com/search?q=rust+lang")
        );
        assert_eq!(
            DuckDuckGoProvider.build_url("privacy?").as_deref(),
            Some("https://duckduckgo.com/?q=privacy%3F")
        );
        assert_eq!(
            BingProvider.build_url("a+b=c&d").as_deref(),
            Some("https://www.bing.com/search?q=a%2Bb%3Dc%26d")
        );
        assert_eq!(GoogleProvider.build_url("   "), None);
    }
}
