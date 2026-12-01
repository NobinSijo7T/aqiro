pub mod apps;
pub mod files;
pub mod fuzzy;
pub mod provider;

pub use apps::AppProvider;
pub use files::FileProvider;
pub use fuzzy::{CompiledFuzzy, FuzzyMatch, fuzzy_match_text};
pub use provider::{SearchContext, SearchProvider};
