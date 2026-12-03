use aqiro_core::storage::now_epoch_secs;
use aqiro_core::{AppConfig, CategoryFilter, QueryParser, SearchResult, UsageStore};
use aqiro_providers::{SearchContext, SearchProvider};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

#[derive(Debug, Clone)]
pub struct SearchResponse {
    pub generation: u64,
    pub raw_query: String,
    pub results: Vec<SearchResult>,
    pub elapsed_ms: f64,
}

#[derive(Clone)]
pub struct SearchEngine {
    providers: Arc<Vec<Arc<dyn SearchProvider>>>,
    usage_store: UsageStore,
    generation: Arc<AtomicU64>,
}

impl SearchEngine {
    pub fn new(providers: Vec<Arc<dyn SearchProvider>>, usage_store: UsageStore) -> Self {
        Self {
            providers: Arc::new(providers),
            usage_store,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn spawn_search(
        &self,
        runtime: &Handle,
        raw_query: String,
        active_tab: CategoryFilter,
        config: AppConfig,
        tx: mpsc::UnboundedSender<SearchResponse>,
    ) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let engine = self.clone();

        runtime.spawn(async move {
            let resp = engine
                .execute_query(generation, &raw_query, active_tab, &config)
                .await;
            if engine.generation.load(Ordering::Relaxed) == generation {
                let _ = tx.send(resp);
            }
        });

        generation
    }

    pub async fn search_once(
        &self,
        raw_query: &str,
        active_tab: CategoryFilter,
        config: &AppConfig,
    ) -> SearchResponse {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.execute_query(generation, raw_query, active_tab, config)
            .await
    }

    pub async fn execute_query(
        &self,
        generation: u64,
        raw_query: &str,
        active_tab: CategoryFilter,
        config: &AppConfig,
    ) -> SearchResponse {
        let start = Instant::now();
        let parsed = Arc::new(QueryParser::parse(raw_query, active_tab));
        let now = now_epoch_secs();

        let ctx = Arc::new(SearchContext {
            generation,
            active_generation: self.generation.clone(),
            max_results: config.behavior.max_results.max(1),
            now_epoch_secs: now,
            app_priority: config.search.app_priority,
            file_priority: config.search.file_priority,
            app_aliases: config.search.app_aliases.clone(),
        });

        let mut join_set = JoinSet::new();
        for provider in self.providers.iter() {
            let id = provider.descriptor().id;
            let enabled = match id.as_str() {
                "apps" => config.search.enable_app_provider,
                "files" => config.search.enable_file_provider,
                _ => true,
            };
            if !enabled {
                continue;
            }
            let provider = provider.clone();
            let parsed = parsed.clone();
            let ctx = ctx.clone();
            join_set.spawn(async move { provider.search(&parsed, &ctx).await });
        }

        let mut merged = Vec::new();
        while let Some(res) = join_set.join_next().await {
            if self.generation.load(Ordering::Relaxed) != generation {
                break;
            }
            if let Ok(mut items) = res {
                merged.append(&mut items);
            }
        }

        if config.behavior.track_usage_history
            && let Ok(usage) = self.usage_store.snapshot_usage()
        {
            for item in &mut merged {
                let key = format!("{}::{}", item.provider_id, item.result_id);
                if let Some(rec) = usage.get(&key) {
                    item.usage_score = UsageStore::compute_usage_boost(*rec, now);
                }
            }
        }

        merged.sort_by(|a, b| {
            b.combined_score()
                .total_cmp(&a.combined_score())
                .then_with(|| a.title.cmp(&b.title))
        });
        let browse_all_apps = (raw_query.trim().is_empty()
            && matches!(active_tab, CategoryFilter::All | CategoryFilter::Apps))
            || active_tab == CategoryFilter::Apps;
        if !browse_all_apps {
            merged.truncate(config.behavior.max_results.max(1));
        }

        SearchResponse {
            generation,
            raw_query: raw_query.to_string(),
            results: merged,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqiro_indexer::FileIndex;
    use aqiro_providers::FileProvider;
    use std::fs;

    #[tokio::test]
    async fn file_search_ranks_and_filters() {
        let base =
            std::env::temp_dir().join(format!("findanything-search-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create temp");
        fs::write(base.join("quarterly_report.pdf"), b"pdf").expect("write pdf");
        fs::write(base.join("notes.txt"), b"txt").expect("write txt");

        let mut cfg = AppConfig::default();
        cfg.search.indexed_directories = vec![base.clone()];
        cfg.search.enable_app_provider = false;
        cfg.search.enable_file_provider = true;

        let index = FileIndex::new();
        index.rebuild_sync(&cfg.search);

        let store = UsageStore::open_in_memory().expect("db");
        let provider: Arc<dyn SearchProvider> = Arc::new(FileProvider::new(index));
        let engine = SearchEngine::new(vec![provider], store);

        let resp = engine
            .search_once("ext:pdf report", CategoryFilter::All, &cfg)
            .await;

        assert_eq!(resp.results.len(), 1);
        assert_eq!(resp.results[0].title, "quarterly_report.pdf");

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn search_settings_max_results_excluded_dirs_and_provider_toggles_work() {
        let base =
            std::env::temp_dir().join(format!("aqiro-search-settings-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("docs")).expect("create docs");
        fs::create_dir_all(base.join("skip_me")).expect("create excluded dir");
        fs::write(base.join("docs/report_a.txt"), b"a").expect("write a");
        fs::write(base.join("docs/report_b.txt"), b"b").expect("write b");
        fs::write(base.join("docs/report_c.txt"), b"c").expect("write c");
        fs::write(base.join("skip_me/report_excluded.txt"), b"x").expect("write excluded");

        let mut cfg = AppConfig::default();
        cfg.search.indexed_directories = vec![base.clone()];
        cfg.search.excluded_directories = vec!["skip_me".to_string()];
        cfg.search.enable_app_provider = false;
        cfg.search.enable_file_provider = true;
        cfg.behavior.max_results = 2;

        let index = FileIndex::new();
        index.rebuild_sync(&cfg.search);

        let store = UsageStore::open_in_memory().expect("db");
        let provider: Arc<dyn SearchProvider> = Arc::new(FileProvider::new(index));
        let engine = SearchEngine::new(vec![provider], store);

        let limited = engine
            .search_once("report", CategoryFilter::All, &cfg)
            .await;
        assert_eq!(limited.results.len(), 2);
        assert!(
            limited
                .results
                .iter()
                .all(|r| !r.uri_or_payload.contains("skip_me")),
            "excluded directory should not be indexed"
        );

        cfg.behavior.max_results = 10;
        let all_allowed = engine
            .search_once("report", CategoryFilter::All, &cfg)
            .await;
        assert_eq!(all_allowed.results.len(), 3);

        cfg.search.enable_file_provider = false;
        let disabled = engine
            .search_once("report", CategoryFilter::All, &cfg)
            .await;
        assert!(disabled.results.is_empty());

        let _ = fs::remove_dir_all(&base);
    }
}
