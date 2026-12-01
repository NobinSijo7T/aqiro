pub mod tantivy_index;
pub mod watcher;

use aqiro_core::config::SearchConfig;
use aqiro_core::storage::now_epoch_secs;
use aqiro_core::{IndexedEntry, SearchQuery};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::UNIX_EPOCH;
use tantivy_index::TantivyFileStore;
use walkdir::{DirEntry, WalkDir};
pub use watcher::LiveFileWatcher;

#[derive(Debug, Clone)]
pub struct IndexStats {
    pub total_entries: usize,
    pub tantivy_docs: u64,
    pub is_indexing: bool,
    pub is_watching: bool,
    pub incremental_updates: u64,
    pub last_indexed_epoch: Option<i64>,
    pub indexed_roots: Vec<PathBuf>,
}

#[derive(Clone)]
pub struct FileIndex {
    entries: Arc<RwLock<Arc<Vec<IndexedEntry>>>>,
    tantivy: Arc<TantivyFileStore>,
    is_indexing: Arc<AtomicBool>,
    is_watching: Arc<AtomicBool>,
    incremental_updates: Arc<AtomicU64>,
    last_indexed_epoch: Arc<RwLock<Option<i64>>>,
    roots: Arc<RwLock<Vec<PathBuf>>>,
}

impl Default for FileIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl FileIndex {
    pub fn new() -> Self {
        Self::with_index_dir(None)
    }

    pub fn with_index_dir(index_dir: Option<&Path>) -> Self {
        let tantivy = TantivyFileStore::open_or_ram(index_dir).unwrap_or_else(|err| {
            tracing::warn!(?err, "failed to open tantivy dir; using ram index");
            TantivyFileStore::open_or_ram(None).expect("in-memory tantivy index")
        });
        Self {
            entries: Arc::new(RwLock::new(Arc::new(Vec::new()))),
            tantivy: Arc::new(tantivy),
            is_indexing: Arc::new(AtomicBool::new(false)),
            is_watching: Arc::new(AtomicBool::new(false)),
            incremental_updates: Arc::new(AtomicU64::new(0)),
            last_indexed_epoch: Arc::new(RwLock::new(None)),
            roots: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub fn set_watching(&self, watching: bool) {
        self.is_watching.store(watching, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Arc<Vec<IndexedEntry>> {
        self.entries
            .read()
            .expect("file index lock poisoned")
            .clone()
    }

    pub fn stats(&self) -> IndexStats {
        let entries = self.snapshot();
        let last_indexed_epoch = *self
            .last_indexed_epoch
            .read()
            .expect("last_indexed lock poisoned");
        let indexed_roots = self
            .roots
            .read()
            .expect("indexed_roots lock poisoned")
            .clone();
        IndexStats {
            total_entries: entries.len(),
            tantivy_docs: self.tantivy.num_docs(),
            is_indexing: self.is_indexing.load(Ordering::Relaxed),
            is_watching: self.is_watching.load(Ordering::Relaxed),
            incremental_updates: self.incremental_updates.load(Ordering::Relaxed),
            last_indexed_epoch,
            indexed_roots,
        }
    }

    pub fn search_tantivy(
        &self,
        query: &SearchQuery,
        now_epoch_secs: i64,
        limit: usize,
    ) -> Vec<IndexedEntry> {
        self.tantivy
            .search(query, now_epoch_secs, limit)
            .unwrap_or_default()
    }

    pub fn apply_incremental_batch(&self, upserts: &[IndexedEntry], removals: &[PathBuf]) {
        if upserts.is_empty() && removals.is_empty() {
            return;
        }
        {
            let mut guard = self.entries.write().expect("file index lock poisoned");
            let mut by_path: HashMap<PathBuf, IndexedEntry> =
                guard.iter().map(|e| (e.path.clone(), e.clone())).collect();
            for p in removals {
                by_path.remove(p);
            }
            for e in upserts {
                by_path.insert(e.path.clone(), e.clone());
            }
            *guard = Arc::new(by_path.into_values().collect());
        }

        if let Err(err) = self.tantivy.apply_batch(upserts, removals) {
            tracing::warn!(?err, "tantivy incremental batch update failed");
        }
        self.incremental_updates
            .fetch_add((upserts.len() + removals.len()) as u64, Ordering::Relaxed);
    }

    pub fn remove_path(&self, path: &Path) {
        self.apply_incremental_batch(&[], &[path.to_path_buf()]);
    }

    pub fn insert_entries_for_test(&self, entries: Vec<IndexedEntry>) {
        if let Err(err) = self.tantivy.replace_all(&entries) {
            tracing::warn!(?err, "tantivy replace_all failed");
        }
        let mut guard = self.entries.write().expect("file index lock poisoned");
        *guard = Arc::new(entries);
    }

    pub fn spawn_rebuild(&self, config: SearchConfig) {
        if self
            .is_indexing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let this = self.clone();
        std::thread::Builder::new()
            .name("aqiro-indexer".to_string())
            .spawn(move || {
                this.rebuild_inner(&config);
            })
            .ok();
    }

    pub fn rebuild_sync(&self, config: &SearchConfig) {
        self.is_indexing.store(true, Ordering::SeqCst);
        self.rebuild_inner(config);
    }

    fn rebuild_inner(&self, config: &SearchConfig) {
        let collected = scan_directories(config);
        let count = collected.len();
        if let Err(err) = self.tantivy.replace_all(&collected) {
            tracing::warn!(?err, "tantivy index commit failed");
        }
        {
            let mut guard = self.entries.write().expect("file index lock poisoned");
            *guard = Arc::new(collected);
        }
        {
            let mut roots = self.roots.write().expect("indexed_roots lock poisoned");
            *roots = config.indexed_directories.clone();
        }
        {
            let mut ts = self
                .last_indexed_epoch
                .write()
                .expect("last_indexed lock poisoned");
            *ts = Some(now_epoch_secs());
        }
        self.is_indexing.store(false, Ordering::SeqCst);
        tracing::info!(
            entries = count,
            tantivy_docs = self.tantivy.num_docs(),
            "file & tantivy index build completed"
        );
    }
}

pub fn scan_directories(config: &SearchConfig) -> Vec<IndexedEntry> {
    let excluded_lower: Vec<String> = config
        .excluded_directories
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut out = Vec::new();
    let max_files = config.max_indexed_files.max(1);

    for root in &config.indexed_directories {
        if !root.exists() {
            continue;
        }
        let walker = WalkDir::new(root)
            .follow_links(false)
            .max_depth(config.max_index_depth.max(1))
            .into_iter()
            .filter_entry(|e| !is_excluded_entry(e, &excluded_lower));

        for entry in walker.flatten() {
            if entry.depth() == 0 {
                continue;
            }
            if out.len() >= max_files {
                return out;
            }
            if let Some(item) = build_indexed_entry(&entry) {
                out.push(item);
            }
        }
    }

    out
}

fn is_excluded_entry(entry: &DirEntry, excluded_lower: &[String]) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
    if name.starts_with('.') && name != ".env" {
        return true;
    }
    excluded_lower.iter().any(|ex| ex == &name)
}

fn build_indexed_entry(entry: &DirEntry) -> Option<IndexedEntry> {
    let meta = entry.metadata().ok()?;
    build_entry_with_meta(entry.path(), &meta)
}

pub fn build_entry_from_path(path: &Path) -> Option<IndexedEntry> {
    let meta = std::fs::metadata(path).ok()?;
    build_entry_with_meta(path, &meta)
}

fn build_entry_with_meta(path: &Path, meta: &std::fs::Metadata) -> Option<IndexedEntry> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let name_lower = name.to_ascii_lowercase();
    let is_dir = meta.is_dir();
    let size_bytes = if is_dir { 0 } else { meta.len() };
    let modified_epoch_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let extension = if is_dir {
        None
    } else {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
    };
    let parent_display = path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();

    Some(IndexedEntry {
        path: path.to_path_buf(),
        name,
        name_lower,
        parent_display,
        extension,
        is_dir,
        size_bytes,
        modified_epoch_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqiro_core::{CategoryFilter, QueryParser};
    use std::fs;
    use std::time::Duration;

    #[test]
    fn scans_temp_directory_and_queries_tantivy() {
        let base =
            std::env::temp_dir().join(format!("findanything-idx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("docs")).expect("create docs");
        fs::create_dir_all(base.join("node_modules/pkg")).expect("create node_modules");
        fs::write(base.join("docs/annual_report_2026.pdf"), b"hello").expect("write report");
        fs::write(base.join("docs/project_summary.md"), b"world").expect("write summary");
        fs::write(base.join("node_modules/pkg/index.js"), b"ignored").expect("write ignored");

        let cfg = SearchConfig {
            indexed_directories: vec![base.clone()],
            excluded_directories: vec!["node_modules".to_string()],
            max_index_depth: 4,
            max_indexed_files: 100,
            ..SearchConfig::default()
        };

        let index = FileIndex::new();
        index.rebuild_sync(&cfg);
        let stats = index.stats();
        assert!(stats.tantivy_docs >= 3);

        let q = QueryParser::parse("(report OR summary) AND ext:pdf", CategoryFilter::All);
        let hits = index.search_tantivy(&q, now_epoch_secs(), 20);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "annual_report_2026.pdf");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn incremental_notify_watcher_updates_index() {
        let base =
            std::env::temp_dir().join(format!("findanything-watch-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create watch root");

        let cfg = SearchConfig {
            indexed_directories: vec![base.clone()],
            excluded_directories: vec!["node_modules".to_string()],
            max_index_depth: 3,
            max_indexed_files: 100,
            ..SearchConfig::default()
        };

        let index = FileIndex::new();
        index.rebuild_sync(&cfg);
        let _watcher = LiveFileWatcher::start(index.clone(), cfg).expect("start watcher");

        let created = base.join("live_watch_invoice.pdf");
        fs::write(&created, b"invoice").expect("write watched file");

        let mut found = false;
        let q = QueryParser::parse("invoice ext:pdf", CategoryFilter::All);
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(80));
            let hits = index.search_tantivy(&q, now_epoch_secs(), 10);
            if hits.iter().any(|h| h.name == "live_watch_invoice.pdf") {
                found = true;
                break;
            }
        }
        assert!(
            found,
            "expected notify watcher to index new file incrementally"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
