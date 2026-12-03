use crate::fuzzy::{CompiledFuzzy, matches_wildcard};
use crate::provider::{SearchContext, SearchProvider};
use aqiro_core::{
    ActionKind, CategoryFilter, FilePreviewInfo, FileTypeFilter, IconHint, IndexedEntry,
    ProviderDescriptor, QueryExpr, ResultAction, ResultCategory, SearchQuery, SearchResult,
};
use aqiro_indexer::FileIndex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

pub struct FileProvider {
    index: FileIndex,
}

impl FileProvider {
    pub fn new(index: FileIndex) -> Self {
        Self { index }
    }
}

impl SearchProvider for FileProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            id: "files".to_string(),
            name: "Files & Folders".to_string(),
            description: "Tantivy-indexed filename, folder, boolean, and metadata search"
                .to_string(),
            prefix: Some("file".to_string()),
            default_priority: 60,
        }
    }

    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
        ctx: &'a SearchContext,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchResult>> + Send + 'a>> {
        Box::pin(async move {
            if !matches!(
                query.category,
                CategoryFilter::All
                    | CategoryFilter::Files
                    | CategoryFilter::Folders
                    | CategoryFilter::Docs
                    | CategoryFilter::Images
            ) {
                return Vec::new();
            }

            if query.text.trim().is_empty()
                && !query.has_file_filters()
                && query.exact_phrases.is_empty()
                && query.category == CategoryFilter::All
            {
                return Vec::new();
            }

            let candidate_limit = (ctx.max_results * 8).clamp(120, 400);
            let tantivy_candidates = if !query.has_wildcard {
                self.index
                    .search_tantivy(query, ctx.now_epoch_secs, candidate_limit)
            } else {
                Vec::new()
            };

            let positive_terms = query.positive_terms();
            let mut matchers = HashMap::new();
            for term in &positive_terms {
                matchers
                    .entry(term.clone())
                    .or_insert_with(|| CompiledFuzzy::new(term));
            }
            let matchers_cell = RefCell::new(matchers);

            let text_matcher = |pat: &str, name: &str, is_wc: bool| -> bool {
                if is_wc {
                    matches_wildcard(pat, name)
                } else {
                    let mut map = matchers_cell.borrow_mut();
                    map.entry(pat.to_string())
                        .or_insert_with(|| CompiledFuzzy::new(pat))
                        .matches(name)
                }
            };

            let mut scored = if !tantivy_candidates.is_empty() {
                collect_scored_candidates(
                    &tantivy_candidates,
                    query,
                    ctx,
                    &positive_terms,
                    &matchers_cell,
                    &text_matcher,
                )
            } else {
                Vec::new()
            };

            if scored.is_empty() {
                let snapshot = self.index.snapshot();
                scored = collect_scored_candidates(
                    &snapshot,
                    query,
                    ctx,
                    &positive_terms,
                    &matchers_cell,
                    &text_matcher,
                );
            }

            scored.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| a.entry.name.cmp(&b.entry.name))
            });
            scored.truncate(ctx.max_results);

            let mut map = matchers_cell.borrow_mut();
            scored
                .into_iter()
                .map(|cand| materialize_result(cand, query, &positive_terms, &mut map))
                .collect()
        })
    }
}

struct ScoredCandidate {
    entry: IndexedEntry,
    category: ResultCategory,
    score: f64,
}

fn collect_scored_candidates<F>(
    entries: &[IndexedEntry],
    query: &SearchQuery,
    ctx: &SearchContext,
    positive_terms: &[String],
    matchers_cell: &RefCell<HashMap<String, CompiledFuzzy>>,
    text_matcher: &F,
) -> Vec<ScoredCandidate>
where
    F: Fn(&str, &str, bool) -> bool,
{
    let mut out = Vec::new();
    let simple_single_term = match &query.expr {
        QueryExpr::Atom(aqiro_core::QueryAtom::Term(t)) => Some(t.as_str()),
        _ => None,
    };

    for entry in entries {
        if ctx.is_cancelled() {
            out.clear();
            return out;
        }

        let category = classify_entry(entry);
        if !query.category.matches_category(category) {
            continue;
        }

        let score = if let Some(term) = simple_single_term {
            // Fast path for single fuzzy term without allocating/evaluating AST repeatedly
            let mut map = matchers_cell.borrow_mut();
            let compiled = map
                .entry(term.to_string())
                .or_insert_with(|| CompiledFuzzy::new(term));
            if !compiled.matches(&entry.name) {
                continue;
            }
            let base = if entry.name_lower == term.to_ascii_lowercase() {
                200.0
            } else if entry.name_lower.starts_with(&term.to_ascii_lowercase()) {
                140.0
            } else {
                80.0
            };
            base + (ctx.file_priority as f64)
        } else {
            if !query
                .expr
                .evaluate_entry(entry, ctx.now_epoch_secs, text_matcher)
            {
                continue;
            }
            let base = if query.has_wildcard {
                180.0
            } else if positive_terms.is_empty() {
                30.0
            } else {
                let mut map = matchers_cell.borrow_mut();
                let mut best = 25.0_f64;
                for term in positive_terms {
                    let compiled = map
                        .entry(term.clone())
                        .or_insert_with(|| CompiledFuzzy::new(term));
                    if let Some(m) = compiled.score_with_indices(&entry.name) {
                        best = best.max(m.score);
                    }
                }
                best
            };
            base + (ctx.file_priority as f64)
        };

        out.push(ScoredCandidate {
            entry: entry.clone(),
            category,
            score,
        });
    }

    out
}

fn materialize_result(
    cand: ScoredCandidate,
    query: &SearchQuery,
    positive_terms: &[String],
    matchers: &mut HashMap<String, CompiledFuzzy>,
) -> SearchResult {
    let entry = cand.entry;
    let mut best_score = cand.score;
    let mut match_indices = Vec::new();

    if !query.has_wildcard && !positive_terms.is_empty() {
        for term in positive_terms {
            let compiled = matchers
                .entry(term.clone())
                .or_insert_with(|| CompiledFuzzy::new(term));
            if let Some(m) = compiled.score_with_indices(&entry.name) {
                best_score = best_score.max(m.score);
                match_indices.extend(m.indices);
            }
        }
        match_indices.sort_unstable();
        match_indices.dedup();
    }

    let actions = build_file_actions(&entry);
    let icon = if entry.is_dir {
        IconHint::Folder
    } else {
        IconHint::File {
            extension: entry.extension.clone(),
        }
    };

    SearchResult {
        provider_id: "files".to_string(),
        result_id: entry.path.display().to_string(),
        title: entry.name.clone(),
        description: format!("{} — {}", entry.parent_display, format_entry_meta(&entry)),
        icon,
        category: cand.category,
        relevance_score: best_score,
        usage_score: 0.0,
        uri_or_payload: entry.path.display().to_string(),
        title_match_indices: match_indices,
        actions,
        preview: Some(FilePreviewInfo {
            path: entry.path,
            size_bytes: entry.size_bytes,
            modified_epoch_secs: entry.modified_epoch_secs,
            extension: entry.extension,
            is_dir: entry.is_dir,
        }),
        intelli_info: None,
    }
}

fn classify_entry(entry: &IndexedEntry) -> ResultCategory {
    if entry.is_dir {
        return ResultCategory::Folder;
    }
    let ext = entry.extension.as_deref();
    if FileTypeFilter::Image.matches(false, ext) {
        ResultCategory::Image
    } else if FileTypeFilter::Document.matches(false, ext) {
        ResultCategory::Document
    } else {
        ResultCategory::File
    }
}

pub(crate) fn build_file_actions(entry: &IndexedEntry) -> Vec<ResultAction> {
    let mut actions = vec![
        ResultAction {
            id: "open".to_string(),
            label: if entry.is_dir {
                "Open Folder".to_string()
            } else {
                "Open File".to_string()
            },
            shortcut_hint: Some("Enter".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::OpenPath {
                path: entry.path.clone(),
            },
        },
        ResultAction {
            id: "reveal".to_string(),
            label: "Reveal in File Manager".to_string(),
            shortcut_hint: Some("Ctrl+R".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::RevealInFileManager {
                path: entry.path.clone(),
            },
        },
        ResultAction {
            id: "copy_path".to_string(),
            label: "Copy Full Path".to_string(),
            shortcut_hint: Some("Ctrl+C".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::CopyText {
                text: entry.path.display().to_string(),
            },
        },
        ResultAction {
            id: "copy_name".to_string(),
            label: "Copy Filename".to_string(),
            shortcut_hint: Some("Ctrl+Shift+C".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::CopyText {
                text: entry.name.clone(),
            },
        },
    ];

    if !entry.is_dir {
        actions.insert(
            1,
            ResultAction {
                id: "open_with".to_string(),
                label: "Open With...".to_string(),
                shortcut_hint: Some("Ctrl+O".to_string()),
                requires_confirmation: false,
                is_destructive: false,
                kind: ActionKind::OpenWith {
                    path: entry.path.clone(),
                },
            },
        );
    }

    actions.push(ResultAction {
        id: "delete".to_string(),
        label: "Move to Trash / Delete".to_string(),
        shortcut_hint: Some("Del".to_string()),
        requires_confirmation: true,
        is_destructive: true,
        kind: ActionKind::DeletePath {
            path: entry.path.clone(),
        },
    });

    actions
}

pub fn format_entry_meta(entry: &IndexedEntry) -> String {
    if entry.is_dir {
        "Folder".to_string()
    } else {
        format_bytes(entry.size_bytes)
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
