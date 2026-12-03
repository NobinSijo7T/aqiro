pub mod apps;
pub mod files;
pub mod fuzzy;
pub mod intelli;
pub mod provider;
pub mod web_search;

pub use apps::AppProvider;
pub use files::FileProvider;
pub use fuzzy::{CompiledFuzzy, FuzzyMatch, fuzzy_match_text};
pub use intelli::{HybridRankingWeights, IntelliSearchProvider};
pub use provider::{SearchContext, SearchProvider};
pub use web_search::{
    BingProvider, BraveSearchProvider, DuckDuckGoProvider, GoogleProvider, WebSearchProvider,
    all_web_search_providers, provider_for_engine,
};
