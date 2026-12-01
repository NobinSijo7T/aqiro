use aqiro_core::storage::now_epoch_secs;
use aqiro_core::{AppConfig, CategoryFilter, IndexedEntry, UsageStore};
use aqiro_indexer::FileIndex;
use aqiro_providers::{FileProvider, SearchProvider};
use aqiro_search::SearchEngine;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[tokio::test]
async fn benchmark_25k_files_boolean_and_filtered_queries_under_100ms() {
    let now = now_epoch_secs();
    let total = 25_000_usize;
    let exts = ["pdf", "docx", "md", "rs", "png", "csv", "txt"];
    let folders = [
        "/home/user/Documents/Finance",
        "/home/user/Documents/Engineering",
        "/home/user/Downloads",
        "/home/user/Projects/FindAnything",
        "/home/user/Pictures/Screenshots",
    ];

    let mut entries = Vec::with_capacity(total);
    for i in 0..total {
        let ext = exts[i % exts.len()];
        let folder = folders[i % folders.len()];
        let prefix = match i % 5 {
            0 => "annual_report",
            1 => "project_summary",
            2 => "invoice_record",
            3 => "architecture_notes",
            _ => "quarterly_budget",
        };
        let name = if i % 250 == 0 {
            format!("{prefix}_draft_{i}.{ext}")
        } else {
            format!("{prefix}_{i}.{ext}")
        };
        entries.push(IndexedEntry {
            path: PathBuf::from(format!("{folder}/{name}")),
            name_lower: name.to_ascii_lowercase(),
            name,
            parent_display: folder.to_string(),
            extension: Some(ext.to_string()),
            is_dir: false,
            size_bytes: ((i % 20) as u64 + 1) * 512 * 1024,
            modified_epoch_secs: now - ((i % 45) as i64) * 3600,
        });
    }

    let index = FileIndex::new();
    let build_start = Instant::now();
    index.insert_entries_for_test(entries);
    let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(index.stats().tantivy_docs as usize, total);

    let mut cfg = AppConfig::default();
    cfg.search.enable_app_provider = false;
    cfg.search.enable_file_provider = true;
    cfg.behavior.max_results = 30;

    let store = UsageStore::open_in_memory().expect("in-memory usage db");
    let provider: Arc<dyn SearchProvider> = Arc::new(FileProvider::new(index));
    let engine = SearchEngine::new(vec![provider], store);

    let queries = [
        "report",
        "(report OR summary) AND ext:pdf",
        "invoice -draft ext:pdf",
        "size:>5mb modified:last7days",
        "ext:rs OR ext:md",
        "anrpt",
    ];

    let mut latencies_ms = Vec::new();
    for q in queries {
        let resp = engine.search_once(q, CategoryFilter::All, &cfg).await;
        assert!(
            !resp.results.is_empty(),
            "expected non-empty results for benchmark query '{q}'"
        );
        latencies_ms.push((q, resp.elapsed_ms, resp.results.len()));
    }

    let mut sorted: Vec<f64> = latencies_ms.iter().map(|(_, ms, _)| *ms).collect();
    sorted.sort_by(f64::total_cmp);
    let p95 = sorted[((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)];

    println!("Tantivy 25k index build: {build_ms:.2} ms");
    for (q, ms, count) in &latencies_ms {
        println!("Query '{q}': {ms:.2} ms ({count} hits)");
    }
    println!("p95 latency: {p95:.2} ms");

    assert!(
        p95 < 100.0,
        "expected p95 search latency < 100 ms over 25k files, got {p95:.2} ms"
    );
}
