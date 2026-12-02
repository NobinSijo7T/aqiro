pub mod config;
pub mod error;
pub mod logging;
pub mod model;
pub mod modes;
pub mod query;
pub mod storage;

pub use config::{
    AppConfig, AppPaths, AppearanceConfig, BehaviorConfig, HotkeyConfig, LayoutConfig,
    LayoutDensity, LegacyLocations, MigrationReport, OnboardingConfig, SearchConfig, ThemeMode,
};
pub use error::{CoreError, Result};
pub use logging::{
    DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, LogSinkWriter, RotatingLogFile,
    install_panic_hook,
};
pub use model::{
    ActionKind, FilePreviewInfo, IconHint, IndexedEntry, MatchSpan, ProviderDescriptor,
    ResultAction, ResultCategory, SearchResult,
};
pub use modes::{
    AiConfig, AiProviderKind, GroqConfig, OllamaConfig, SearchMode, WebGroundingConfig,
    WebSearchEngine, WebSearchModeConfig,
};
pub use query::{
    CategoryFilter, FileTypeFilter, ModifiedFilter, QueryAtom, QueryExpr, QueryParser, SearchQuery,
    SizeFilter, SizeOp,
};
pub use storage::UsageStore;
