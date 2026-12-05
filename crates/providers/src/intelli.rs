use crate::files::build_file_actions;
use crate::provider::{SearchContext, SearchProvider};
use aqiro_core::{
    CategoryFilter, FilePreviewInfo, IconHint, IndexedEntry, IntelliMatchInfo, ProviderDescriptor,
    ResultCategory, SearchQuery, SearchResult,
};
use aqiro_indexer::{
    ContentSourceKind, IntelliChunkHit, IntelliStore, IntelliWorkerHandle, build_entry_from_path,
};
use aqiro_semantic::SemanticService;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

/// Centralized hybrid ranking weights for Intelli Search.
#[derive(Debug, Clone, Copy)]
pub struct HybridRankingWeights {
    pub filename_exact_or_contains: f64,
    pub exact_phrase_in_content: f64,
    pub all_terms_in_content: f64,
    pub lexical_bm25_scale: f64,
    pub ocr_match_bonus: f64,
    pub semantic_similarity_scale: f64,
    pub freshness_max_bonus: f64,
    pub min_semantic_cosine: f32,
}

impl Default for HybridRankingWeights {
    fn default() -> Self {
        Self {
            filename_exact_or_contains: 95.0,
            exact_phrase_in_content: 115.0,
            all_terms_in_content: 65.0,
            lexical_bm25_scale: 9.0,
            ocr_match_bonus: 18.0,
            semantic_similarity_scale: 130.0,
            freshness_max_bonus: 12.0,
            min_semantic_cosine: 0.18,
        }
    }
}

pub struct IntelliSearchProvider {
    store: IntelliStore,
    weights: HybridRankingWeights,
    worker: Option<IntelliWorkerHandle>,
}

impl IntelliSearchProvider {
    pub fn new(store: IntelliStore) -> Self {
        Self {
            store,
            weights: HybridRankingWeights::default(),
            worker: None,
        }
    }

    pub fn with_worker(store: IntelliStore, worker: IntelliWorkerHandle) -> Self {
        Self {
            store,
            weights: HybridRankingWeights::default(),
            worker: Some(worker),
        }
    }
}

impl SearchProvider for IntelliSearchProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            id: "intelli".to_string(),
            name: "Intelli Search".to_string(),
            description:
                "Local full-text, PP-OCRv5 image/PDF OCR, and All-MiniLM-L6-v2 semantic retrieval"
                    .to_string(),
            prefix: None,
            default_priority: 75,
        }
    }

    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
        ctx: &'a SearchContext,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchResult>> + Send + 'a>> {
        Box::pin(async move {
            if !ctx.intelli_search {
                return Vec::new();
            }
            if !matches!(
                query.category,
                CategoryFilter::All
                    | CategoryFilter::Files
                    | CategoryFilter::Docs
                    | CategoryFilter::Images
            ) {
                return Vec::new();
            }

            let raw_q = query.raw.trim();
            if raw_q.is_empty() || query.text.trim().is_empty() && query.exact_phrases.is_empty() {
                return Vec::new();
            }
            if ctx.is_cancelled() {
                return Vec::new();
            }

            let search_text = if query.text.trim().is_empty() {
                query.exact_phrases.join(" ")
            } else {
                query.text.clone()
            };
            let q_lower = search_text.to_ascii_lowercase();
            let q_terms: Vec<&str> = q_lower
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 2)
                .collect();

            let cand_limit = (ctx.max_results * 4).clamp(30, 120);
            let lexical_hits = self.store.search_content_tantivy(&search_text, cand_limit);
            if ctx.is_cancelled() {
                return Vec::new();
            }

            // Semantic query embedding (1 inference, cached in LRU); falls back cleanly if unavailable.
            // ONNX inference is synchronous. Keep it off Tokio's async worker
            // threads so one query cannot stall unrelated search providers or
            // other runtime work while the model is running.
            let worker = self.worker.clone();
            let query_for_embedding = search_text.clone();
            let active_generation = ctx.active_generation.clone();
            let generation = ctx.generation;
            let query_embedding = tokio::task::spawn_blocking(move || {
                if active_generation.load(std::sync::atomic::Ordering::Relaxed) != generation {
                    return Err("search request was superseded".to_string());
                }
                if let Some(worker) = worker {
                    worker.embed_query_sync(&query_for_embedding)
                } else {
                    SemanticService::embed_query(&query_for_embedding)
                }
            })
            .await
            .unwrap_or_else(|err| Err(format!("query embedding task failed: {err}")));
            if ctx.is_cancelled() {
                return Vec::new();
            }
            let semantic_hits = match query_embedding {
                Ok(q_vec) => self.store.search_semantic(
                    &q_vec,
                    cand_limit,
                    self.weights.min_semantic_cosine,
                    &ctx.intelli_config,
                ),
                Err(err) => {
                    tracing::warn!(%err, "Intelli Search semantic query embedding failed; using lexical matches");
                    Vec::new()
                }
            };

            if lexical_hits.is_empty() && semantic_hits.is_empty() {
                return Vec::new();
            }

            let mut per_file: HashMap<PathBuf, FileAggregate> = HashMap::new();
            for hit in lexical_hits {
                if !matches_category_filter(query.category, &hit.file_kind) {
                    continue;
                }
                let entry = per_file
                    .entry(hit.path.clone())
                    .or_insert_with(|| FileAggregate::new(&hit));
                entry.add_lexical(hit);
            }
            for hit in semantic_hits {
                if !matches_category_filter(query.category, &hit.file_kind) {
                    continue;
                }
                let entry = per_file
                    .entry(hit.path.clone())
                    .or_insert_with(|| FileAggregate::new(&hit));
                entry.add_semantic(hit);
            }

            let mut results = Vec::with_capacity(per_file.len());
            for (path, agg) in per_file {
                if !path.exists() {
                    continue;
                }
                let Some(fs_entry) = build_entry_from_path(&path) else {
                    continue;
                };
                if let Some(res) = build_ranked_result(
                    agg,
                    fs_entry,
                    &q_lower,
                    &q_terms,
                    query.exact_phrases.as_slice(),
                    ctx.now_epoch_secs,
                    ctx.file_priority,
                    self.weights,
                ) {
                    results.push(res);
                }
            }

            results.sort_by(|a, b| {
                b.relevance_score
                    .total_cmp(&a.relevance_score)
                    .then_with(|| a.title.cmp(&b.title))
            });
            results.truncate(ctx.max_results);
            results
        })
    }
}

struct FileAggregate {
    file_kind: String,
    best_lexical_score: f32,
    best_lexical_hit: Option<IntelliChunkHit>,
    best_semantic_score: f32,
    best_semantic_hit: Option<IntelliChunkHit>,
}

impl FileAggregate {
    fn new(hit: &IntelliChunkHit) -> Self {
        Self {
            file_kind: hit.file_kind.clone(),
            best_lexical_score: 0.0,
            best_lexical_hit: None,
            best_semantic_score: 0.0,
            best_semantic_hit: None,
        }
    }

    fn add_lexical(&mut self, hit: IntelliChunkHit) {
        if hit.score > self.best_lexical_score {
            self.best_lexical_score = hit.score;
            self.best_lexical_hit = Some(hit);
        }
    }

    fn add_semantic(&mut self, hit: IntelliChunkHit) {
        if hit.score > self.best_semantic_score {
            self.best_semantic_score = hit.score;
            self.best_semantic_hit = Some(hit);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_ranked_result(
    agg: FileAggregate,
    entry: IndexedEntry,
    q_lower: &str,
    q_terms: &[&str],
    exact_phrases: &[String],
    now_epoch: i64,
    file_priority: i32,
    w: HybridRankingWeights,
) -> Option<SearchResult> {
    let best_hit = match (&agg.best_lexical_hit, &agg.best_semantic_hit) {
        (Some(lh), Some(sh)) => {
            if agg.best_lexical_score >= 2.5 || agg.best_semantic_score < 0.35 {
                lh
            } else {
                sh
            }
        }
        (Some(lh), None) => lh,
        (None, Some(sh)) => sh,
        (None, None) => return None,
    };

    let content_lower = best_hit.content_text.to_ascii_lowercase();
    let filename_match = entry.name_lower.contains(q_lower)
        || (!q_terms.is_empty() && q_terms.iter().all(|t| entry.name_lower.contains(t)));
    let exact_phrase_hit = content_lower.contains(q_lower)
        || (!exact_phrases.is_empty()
            && exact_phrases
                .iter()
                .all(|p| content_lower.contains(&p.to_ascii_lowercase())));
    let all_terms_hit = !q_terms.is_empty() && q_terms.iter().all(|t| content_lower.contains(t));
    let is_ocr = matches!(
        best_hit.source_kind,
        ContentSourceKind::ImageOcr | ContentSourceKind::PdfOcr
    );

    let mut score = f64::from(file_priority);
    if filename_match {
        score += w.filename_exact_or_contains;
    }
    if exact_phrase_hit {
        score += w.exact_phrase_in_content;
    } else if all_terms_hit {
        score += w.all_terms_in_content;
    }
    if agg.best_lexical_score > 0.0 {
        score += f64::from(agg.best_lexical_score.clamp(0.0, 12.0)) * w.lexical_bm25_scale;
    }
    if agg.best_semantic_score > 0.0 {
        score += f64::from(agg.best_semantic_score) * w.semantic_similarity_scale;
    }
    if is_ocr && (agg.best_lexical_score > 0.0 || exact_phrase_hit || all_terms_hit) {
        score += w.ocr_match_bonus;
    }

    let age_hours = ((now_epoch - entry.modified_epoch_secs).max(0) as f64) / 3600.0;
    score += w.freshness_max_bonus / (1.0 + age_hours / 72.0);

    // Build concise explanatory badges (max 2 relevant labels, no clutter)
    let mut badges = Vec::with_capacity(2);
    if filename_match {
        badges.push("Filename Match".to_string());
    } else if is_ocr && agg.best_lexical_score > 0.0 {
        badges.push("OCR Match".to_string());
    } else if agg.best_lexical_score > 0.0 || exact_phrase_hit {
        badges.push("Content Match".to_string());
    } else {
        badges.push("Semantic Match".to_string());
    }

    if let Some(pg) = best_hit.page_number {
        badges.push(format!("PDF · Page {pg}"));
    } else if is_ocr {
        badges.push("Image · OCR".to_string());
    } else if let Some(line) = best_hit.line_start {
        badges.push(format!("Text · Line {line}"));
    }

    let snippet = extract_concise_snippet(&best_hit.content_text, q_terms, 150);
    let category = match agg.file_kind.as_str() {
        "image" => ResultCategory::Image,
        _ => ResultCategory::Document,
    };

    let actions = build_file_actions(&entry);
    let title_match_indices = if filename_match {
        find_simple_indices(&entry.name, q_lower)
    } else {
        Vec::new()
    };

    Some(SearchResult {
        provider_id: "intelli".to_string(),
        result_id: entry.path.display().to_string(),
        title: entry.name.clone(),
        description: format!("{}  ·  {}", entry.parent_display, snippet),
        icon: IconHint::File {
            extension: entry.extension.clone(),
        },
        category,
        relevance_score: score,
        usage_score: 0.0,
        uri_or_payload: entry.path.display().to_string(),
        title_match_indices,
        actions,
        preview: Some(FilePreviewInfo {
            path: entry.path,
            size_bytes: entry.size_bytes,
            modified_epoch_secs: entry.modified_epoch_secs,
            extension: entry.extension,
            is_dir: false,
        }),
        intelli_info: Some(IntelliMatchInfo {
            badges,
            snippet,
            page_number: best_hit.page_number,
            line_number: best_hit.line_start,
            extracted_preview: Some(best_hit.content_text.clone()),
        }),
    })
}

fn matches_category_filter(cat: CategoryFilter, file_kind: &str) -> bool {
    match cat {
        CategoryFilter::All | CategoryFilter::Files => true,
        CategoryFilter::Images => file_kind == "image",
        CategoryFilter::Docs => file_kind == "pdf" || file_kind == "text",
        _ => false,
    }
}

fn extract_concise_snippet(text: &str, q_terms: &[&str], max_chars: usize) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let lower = clean.to_ascii_lowercase();
    let hit_byte = q_terms
        .iter()
        .filter_map(|t| lower.find(t))
        .min()
        .unwrap_or(0);

    let start_char = clean[..hit_byte].chars().count().saturating_sub(36);
    let snippet: String = clean.chars().skip(start_char).take(max_chars).collect();
    let prefix = if start_char > 0 { "…" } else { "" };
    let suffix = if start_char + max_chars < clean.chars().count() {
        "…"
    } else {
        ""
    };
    format!("{prefix}{snippet}{suffix}")
}

fn find_simple_indices(haystack: &str, needle_lower: &str) -> Vec<usize> {
    let hl = haystack.to_ascii_lowercase();
    if let Some(byte_start) = hl.find(needle_lower) {
        let char_start = hl[..byte_start].chars().count();
        let len = needle_lower.chars().count();
        (char_start..char_start + len).collect()
    } else {
        Vec::new()
    }
}
