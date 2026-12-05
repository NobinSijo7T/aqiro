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
            intelli_search: config.intelli.enabled,
            intelli_config: config.intelli.clone(),
        });

        let mut join_set = JoinSet::new();
        for provider in self.providers.iter() {
            let id = provider.descriptor().id;
            let enabled = match id.as_str() {
                "apps" => config.search.enable_app_provider,
                "files" => config.search.enable_file_provider,
                "intelli" => config.intelli.enabled,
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

        let mut merged = deduplicate_file_and_intelli(merged);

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

fn deduplicate_file_and_intelli(items: Vec<SearchResult>) -> Vec<SearchResult> {
    use std::collections::HashMap;
    let mut out: Vec<SearchResult> = Vec::with_capacity(items.len());
    let mut path_idx: HashMap<String, usize> = HashMap::new();

    for item in items {
        if item.provider_id == "files" || item.provider_id == "intelli" {
            if let Some(&existing_i) = path_idx.get(&item.uri_or_payload) {
                let existing = &mut out[existing_i];
                existing.relevance_score =
                    existing.relevance_score.max(item.relevance_score) + 25.0;
                if existing.title_match_indices.is_empty() && !item.title_match_indices.is_empty() {
                    existing.title_match_indices = item.title_match_indices;
                }
                if existing.intelli_info.is_none() && item.intelli_info.is_some() {
                    existing.intelli_info = item.intelli_info;
                    existing.description = item.description;
                }
                continue;
            }
            path_idx.insert(item.uri_or_payload.clone(), out.len());
        }
        out.push(item);
    }
    out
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
        cfg.intelli.indexed_directories = vec![base.clone()];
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
        cfg.intelli.indexed_directories = vec![base.clone()];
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

    #[tokio::test]
    async fn intelli_search_toggle_retrieves_semantic_and_content_and_respects_off_state() {
        use aqiro_indexer::{IntelliStore, QueuedJob, process_job_sync};
        use aqiro_providers::IntelliSearchProvider;

        let base =
            std::env::temp_dir().join(format!("aqiro-intelli-search-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create temp");

        let notes_path = base.join("project-notes.txt");
        fs::write(
            &notes_path,
            "Rust supports ownership and borrowing to manage memory without a garbage collector.",
        )
        .expect("write notes");
        let name_only_path = base.join("garbage_collector_notes.txt");
        fs::write(
            &name_only_path,
            "Completely unrelated grocery shopping list.",
        )
        .expect("write unrelated");

        let mut cfg = AppConfig::default();
        cfg.search.indexed_directories = vec![base.clone()];
        cfg.intelli.indexed_directories = vec![base.clone()];
        cfg.search.enable_app_provider = false;
        cfg.search.enable_file_provider = true;

        let file_index = FileIndex::new();
        file_index.rebuild_sync(&cfg.search);

        let intelli_store = IntelliStore::open_in_memory().expect("intelli store");
        for p in [&notes_path, &name_only_path] {
            let m = fs::metadata(p).unwrap();
            process_job_sync(
                &intelli_store,
                &QueuedJob {
                    path: p.clone(),
                    size_bytes: m.len(),
                    modified_epoch: 12345,
                },
                &cfg.search,
                &cfg.intelli,
                None,
            );
        }

        let usage = UsageStore::open_in_memory().expect("db");
        let providers: Vec<Arc<dyn SearchProvider>> = vec![
            Arc::new(FileProvider::new(file_index)),
            Arc::new(IntelliSearchProvider::new(intelli_store)),
        ];
        let engine = SearchEngine::new(providers, usage);

        // 1. Toggle OFF: paraphrased query does NOT return project-notes.txt
        cfg.intelli.enabled = false;
        let off_resp = engine
            .search_once(
                "how Rust manages memory without garbage collection",
                CategoryFilter::All,
                &cfg,
            )
            .await;
        assert!(
            !off_resp
                .results
                .iter()
                .any(|r| r.title == "project-notes.txt"),
            "with Intelli Search OFF, paraphrased content query must not hit content"
        );

        // 2. Toggle ON: retrieves project-notes.txt with semantic badge & snippet cleanly
        cfg.intelli.enabled = true;
        let on_resp = engine
            .search_once(
                "how Rust manages memory without garbage collection",
                CategoryFilter::All,
                &cfg,
            )
            .await;
        let hit = on_resp
            .results
            .iter()
            .find(|r| r.title == "project-notes.txt")
            .expect("with Intelli Search ON, paraphrased query should retrieve project-notes.txt");
        assert_eq!(
            on_resp.results.first().map(|r| r.title.as_str()),
            Some("project-notes.txt"),
            "the strongest semantic content match should rank first"
        );
        let info = hit
            .intelli_info
            .as_ref()
            .expect("intelli metadata attached");
        assert!(!info.badges.is_empty());
        assert!(info.snippet.contains("ownership"));

        // 3. Exact filename search stays prioritized
        let fname_resp = engine
            .search_once("garbage_collector_notes", CategoryFilter::All, &cfg)
            .await;
        assert_eq!(
            fname_resp.results.first().map(|r| r.title.as_str()),
            Some("garbage_collector_notes.txt")
        );

        let _ = fs::remove_dir_all(&base);
    }
}
