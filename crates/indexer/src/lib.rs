pub mod extractor;
pub mod intelli_store;
pub mod intelli_worker;
pub mod pdf;
pub mod tantivy_index;
pub mod watcher;

use aqiro_core::config::SearchConfig;
use aqiro_core::storage::now_epoch_secs;
use aqiro_core::{IndexedEntry, SearchQuery};
pub use extractor::{
    ContentSourceKind, ExtractedSegment, ExtractionOutcome, SupportedFileKind,
    classify_supported_extension, extract_file_content,
};
pub use intelli_store::{
    ChunkToPersist, IntelliChunkHit, IntelliProgressDetails, IntelliStore, QueuedJob,
};
pub use intelli_worker::{IntelliWorkerHandle, process_job_sync, run_worker_process};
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
    let excluded_paths = &config.excluded_paths;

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
            .filter_entry(|e| !is_excluded_entry(e, &excluded_lower, excluded_paths));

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

fn is_excluded_entry(
    entry: &DirEntry,
    excluded_lower: &[String],
    excluded_paths: &[PathBuf],
) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
    if name.starts_with('.') && name != ".env" {
        return true;
    }
    excluded_lower.iter().any(|ex| ex == &name)
        || excluded_paths
            .iter()
            .any(|excluded| path_is_within(entry.path(), excluded))
}

pub(crate) fn path_is_within(path: &Path, parent: &Path) -> bool {
    let normalize = |path: &Path| {
        let value = path.to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            value.to_ascii_lowercase()
        } else {
            value
        }
    };
    let path = normalize(path);
    let parent = normalize(parent).trim_end_matches('/').to_string();
    path == parent
        || path
            .strip_prefix(&parent)
            .is_some_and(|suffix| suffix.starts_with('/'))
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

    #[test]
    fn extracts_text_pdf_image_and_handles_incremental_updates_and_recovery() {
        let base = std::env::temp_dir().join(format!("aqiro-intelli-idx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create test root");

        // 1. Text / Markdown / CSV / HTML / UTF-16LE / Corrupted binary
        let txt_path = base.join("rust_ownership.md");
        fs::write(
            &txt_path,
            "# Memory Safety\nRust supports ownership and borrowing to manage memory without a garbage collector.\nLine 3 details.\n",
        )
        .expect("write md");

        let csv_path = base.join("metrics.csv");
        fs::write(&csv_path, "metric,value\nlatency_ms,14\nram_mb,42\n").expect("write csv");

        let html_path = base.join("guide.html");
        fs::write(
            &html_path,
            "<html><head><script>ignored()</script></head><body><h1>Workplace Hazard Identification</h1><p>Inspect risk controls.</p></body></html>",
        )
        .expect("write html");

        let mut utf16 = vec![0xFF, 0xFE];
        for cu in "UTF16 encoded configuration manual".encode_utf16() {
            utf16.extend_from_slice(&cu.to_le_bytes());
        }
        let u16_path = base.join("manual_u16.txt");
        fs::write(&u16_path, utf16).expect("write u16");

        let corrupt_bin = base.join("broken.log");
        fs::write(&corrupt_bin, vec![0u8; 512]).expect("write corrupt log");

        // 2. Multi-page selectable PDF (no OCR expected!)
        let pdf_path = base.join("safety_handbook.pdf");
        let pdf_bytes = crate::pdf::build_minimal_text_pdf_for_test(&[
            "Page one introduces general company handbook overview and onboarding steps.",
            "Page two covers Workplace Hazard Identification and risk mitigation procedures.",
        ]);
        fs::write(&pdf_path, pdf_bytes).expect("write pdf");

        let pdf_outcome =
            extract_file_content(&pdf_path, 10, 2048, 20, 0, |_| {}).expect("extract pdf");
        assert_eq!(pdf_outcome.ocr_jobs_completed, 0);
        assert_eq!(pdf_outcome.segments.len(), 2);
        assert_eq!(pdf_outcome.segments[1].page_number, Some(2));
        assert!(pdf_outcome.segments[1].text.contains("Hazard"));

        // 3. Screenshot PNG with crisp text -> PP-OCRv5 extraction
        let png_path = base.join("screenshot_note.png");
        let mut rgba = image::RgbaImage::from_pixel(360, 120, image::Rgba([255, 255, 255, 255]));
        draw_block_word_aqi(&mut rgba, 30, 30, 6);
        rgba.save(&png_path).expect("save png");

        // 4. Incremental DB + Semantic indexing + recovery verification
        let store = IntelliStore::open_in_memory().expect("open in-memory intelli store");
        let s_cfg = SearchConfig {
            indexed_directories: vec![base.clone()],
            ..SearchConfig::default()
        };
        let i_cfg = aqiro_core::IntelliSearchConfig {
            indexed_directories: vec![base.clone()],
            ..aqiro_core::IntelliSearchConfig::default()
        };
        let tok = aqiro_semantic::SemanticService::load_tokenizer_only().expect("tokenizer");

        for p in [
            &txt_path, &csv_path, &html_path, &u16_path, &pdf_path, &png_path,
        ] {
            let m = fs::metadata(p).unwrap();
            let job = QueuedJob {
                path: p.clone(),
                size_bytes: m.len(),
                modified_epoch: 1000,
            };
            process_job_sync(&store, &job, &s_cfg, &i_cfg, Some(&tok));
        }

        // Corrupted binary log should record a clean failure without crashing
        let cm = fs::metadata(&corrupt_bin).unwrap();
        process_job_sync(
            &store,
            &QueuedJob {
                path: corrupt_bin.clone(),
                size_bytes: cm.len(),
                modified_epoch: 1000,
            },
            &s_cfg,
            &i_cfg,
            Some(&tok),
        );

        let st = store.stats();
        assert_eq!(st.total_indexed_documents, 6);
        assert_eq!(st.images_processed, 1);
        assert_eq!(st.pdfs_processed, 1);
        assert_eq!(st.text_files_processed, 4);
        assert_eq!(st.ocr_jobs_completed, 1);
        assert_eq!(st.failures.len(), 1);
        assert!(st.failures[0].path.contains("broken.log"));

        // Lexical Tantivy content match (HTML stripped script tag)
        let lex_hits = store.search_content_tantivy("Hazard", 10);
        assert!(
            lex_hits
                .iter()
                .any(|h| h.path == pdf_path && h.page_number == Some(2))
        );
        assert!(store.search_content_tantivy("ignored", 10).is_empty());

        let image_ocr_hits = store.search_content_tantivy("AQI", 10);
        assert!(
            image_ocr_hits
                .iter()
                .any(|h| h.path == png_path && h.source_kind == ContentSourceKind::ImageOcr),
            "OCR text from the selected image should be searchable"
        );

        // Semantic similarity retrieval with paraphrased query
        let q_vec = aqiro_semantic::SemanticService::embed_query(
            "how Rust manages memory without garbage collection",
        )
        .expect("query vec");
        let sem_hits = store.search_semantic(&q_vec, 10, 0.18, &i_cfg);
        assert!(
            sem_hits.iter().any(|h| h.path == txt_path),
            "semantic query should retrieve rust_ownership.md, hits: {:?}",
            sem_hits.iter().map(|h| &h.file_name).collect::<Vec<_>>()
        );
        let pdf_query = aqiro_semantic::SemanticService::embed_query(
            "procedures for identifying workplace risks",
        )
        .expect("PDF semantic query vec");
        let pdf_sem_hits = store.search_semantic(&pdf_query, 10, 0.18, &i_cfg);
        assert!(
            pdf_sem_hits.iter().any(|h| h.path == pdf_path),
            "semantic query should retrieve the matching PDF page"
        );

        // Incremental update: modify txt_path (different size & mtime) and delete csv_path
        fs::write(
            &txt_path,
            "Updated document content describing quantum databases.",
        )
        .expect("rewrite txt");
        process_job_sync(
            &store,
            &QueuedJob {
                path: txt_path.clone(),
                size_bytes: fs::metadata(&txt_path).unwrap().len(),
                modified_epoch: 2000,
            },
            &s_cfg,
            &i_cfg,
            Some(&tok),
        );
        assert!(!store.search_content_tantivy("quantum", 5).is_empty());
        assert!(store.search_content_tantivy("borrowing", 5).is_empty());

        store
            .remove_paths(std::slice::from_ref(&csv_path))
            .expect("remove csv");
        assert!(store.search_content_tantivy("latency_ms", 5).is_empty());

        // Interrupted multi-page PDF recovery test
        store
            .mark_in_progress(&pdf_path, "pdf", 500, 1000, "fp1", 1, 1)
            .expect("mark partial");
        assert_eq!(store.get_resume_page(&pdf_path, "fp1"), 1);

        let _ = fs::remove_dir_all(&base);
    }

    fn draw_block_word_aqi(img: &mut image::RgbaImage, ox: u32, oy: u32, scale: u32) {
        let glyphs = [
            [
                0b01110u8, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
            ], // A
            [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
            ], // Q
            [
                0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
            ], // I
        ];
        for (gi, rows) in glyphs.iter().enumerate() {
            let gx = ox + (gi as u32) * 7 * scale;
            for (r, &mask) in rows.iter().enumerate() {
                for c in 0..5u32 {
                    if (mask >> (4 - c)) & 1 == 1 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                img.put_pixel(
                                    gx + c * scale + sx,
                                    oy + (r as u32) * scale + sy,
                                    image::Rgba([15, 15, 15, 255]),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
