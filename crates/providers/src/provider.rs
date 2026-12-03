use aqiro_core::{IntelliSearchConfig, ProviderDescriptor, SearchQuery, SearchResult};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone)]
pub struct SearchContext {
    pub generation: u64,
    pub active_generation: Arc<AtomicU64>,
    pub max_results: usize,
    pub now_epoch_secs: i64,
    pub app_priority: i32,
    pub file_priority: i32,
    pub app_aliases: std::collections::BTreeMap<String, String>,
    pub intelli_search: bool,
    pub intelli_config: IntelliSearchConfig,
}

impl SearchContext {
    pub fn is_cancelled(&self) -> bool {
        self.active_generation.load(Ordering::Relaxed) != self.generation
    }
}

pub trait SearchProvider: Send + Sync {
    fn descriptor(&self) -> ProviderDescriptor;

    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
        ctx: &'a SearchContext,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchResult>> + Send + 'a>>;
}
