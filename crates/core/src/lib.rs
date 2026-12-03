pub mod clipboard;
pub mod config;
pub mod error;
pub mod intelli;
pub mod logging;
pub mod model;
pub mod modes;
pub mod query;
pub mod storage;
pub mod theme_config;

pub use clipboard::{ClipboardEntry, ClipboardEntryKind, ClipboardStore, clipboard_hash_bytes};
pub use config::{
    AppConfig, AppPaths, AppearanceConfig, BehaviorConfig, ClipboardConfig, HotkeyConfig,
    LayoutConfig, LayoutDensity, LegacyLocations, MigrationReport, OnboardingConfig, SearchConfig,
    ThemeMode, UPDATE_CONFIG_SCHEMA_VERSION, UpdateChannel, UpdateCheckInterval, UpdateConfig,
};
pub use error::{CoreError, Result};
pub use intelli::{
    INTELLI_EXTRACTION_VERSION, IntelliFailureRecord, IntelliIndexingStage, IntelliSearchConfig,
    IntelliStatsSnapshot, PerformanceProfile, normalize_folder_input, suggested_intelli_folders,
};
pub use logging::{
    DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, LogSinkWriter, RotatingLogFile,
    install_panic_hook,
};
pub use model::{
    ActionKind, FilePreviewInfo, IconHint, IndexedEntry, IntelliMatchInfo, MatchSpan,
    ProviderDescriptor, ResultAction, ResultCategory, SearchResult,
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
pub use theme_config::{
    AdaptiveIntensity, AdaptiveMode, AdaptiveScope, AdaptiveSource, AdaptiveThemeConfig,
    AdaptiveUpdateBehavior, CachedAdaptiveSnapshot, ExtractedSwatch, PatternConfig,
    PatternPlacement, PatternStyle, THEME_STUDIO_SCHEMA_VERSION,
};
