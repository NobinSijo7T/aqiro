pub mod config;
pub mod error;
pub mod model;
pub mod query;
pub mod storage;

pub use config::{
    AppConfig, AppearanceConfig, BehaviorConfig, HotkeyConfig, LayoutConfig, LayoutDensity,
    SearchConfig, ThemeMode,
};
pub use error::{CoreError, Result};
pub use model::{
    ActionKind, FilePreviewInfo, IconHint, IndexedEntry, MatchSpan, ProviderDescriptor,
    ResultAction, ResultCategory, SearchResult,
};
pub use query::{
    CategoryFilter, FileTypeFilter, ModifiedFilter, QueryAtom, QueryExpr, QueryParser, SearchQuery,
    SizeFilter, SizeOp,
};
pub use storage::UsageStore;
