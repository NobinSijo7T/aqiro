use crate::fuzzy::{fuzzy_match_text, matches_wildcard};
use crate::provider::{SearchContext, SearchProvider};
use aqiro_core::{
    ActionKind, CategoryFilter, IconHint, ProviderDescriptor, ResultAction, ResultCategory,
    SearchQuery, SearchResult,
};
use aqiro_platform::{DiscoveredApp, discover_applications};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

pub struct AppProvider {
    apps: Arc<RwLock<Arc<Vec<DiscoveredApp>>>>,
}

impl Default for AppProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl AppProvider {
    pub fn new() -> Self {
        Self {
            apps: Arc::new(RwLock::new(Arc::new(Vec::new()))),
        }
    }

    pub fn refresh_sync(&self) -> usize {
        let discovered = discover_applications();
        let count = discovered.len();
        let mut guard = self.apps.write().expect("app provider lock poisoned");
        *guard = Arc::new(discovered);
        count
    }

    pub fn spawn_refresh(&self) {
        let apps = self.apps.clone();
        std::thread::Builder::new()
            .name("aqiro-app-discovery".to_string())
            .spawn(move || {
                let discovered = discover_applications();
                let count = discovered.len();
                let mut guard = apps.write().expect("app provider lock poisoned");
                *guard = Arc::new(discovered);
                tracing::info!(apps = count, "application discovery completed");
            })
            .ok();
    }

    pub fn count(&self) -> usize {
        self.apps.read().expect("app provider lock poisoned").len()
    }
}

impl SearchProvider for AppProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            id: "apps".to_string(),
            name: "Applications".to_string(),
            description: "Search installed desktop applications and shortcuts".to_string(),
            prefix: Some("app".to_string()),
            default_priority: 100,
        }
    }

    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
        ctx: &'a SearchContext,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchResult>> + Send + 'a>> {
        Box::pin(async move {
            if !matches!(query.category, CategoryFilter::All | CategoryFilter::Apps) {
                return Vec::new();
            }
            if query.has_file_filters() {
                return Vec::new();
            }

            let snapshot = self
                .apps
                .read()
                .expect("app provider lock poisoned")
                .clone();
            let q_lower = query.text.trim().to_ascii_lowercase();
            let alias_target = ctx
                .app_aliases
                .get(&q_lower)
                .map(|s| s.to_ascii_lowercase());
            let positive_terms = query.positive_terms();
            let has_or = query.expr.has_or();

            let text_matcher = |pat: &str, cand: &str, is_wc: bool| -> bool {
                if is_wc {
                    matches_wildcard(pat, cand)
                } else {
                    fuzzy_match_text(pat, cand).is_some()
                }
            };

            let mut results = Vec::new();
            for app in snapshot.iter() {
                if ctx.is_cancelled() {
                    return Vec::new();
                }

                let name_lower = app.name.to_ascii_lowercase();
                if query.exclusions.iter().any(|ex| name_lower.contains(ex)) {
                    continue;
                }
                if !query.exact_phrases.iter().all(|p| name_lower.contains(p)) {
                    continue;
                }

                let mut best_score = None;
                let mut match_indices = Vec::new();

                if q_lower.is_empty() && !has_or {
                    best_score = Some(20.0);
                } else if has_or {
                    let combined_text = match &app.generic_name {
                        Some(g) => format!("{} {g}", app.name),
                        None => app.name.clone(),
                    };
                    if query.expr.evaluate_text(&combined_text, &text_matcher) {
                        let mut top = 40.0_f64;
                        for term in &positive_terms {
                            if let Some(m) = fuzzy_match_text(term, &app.name) {
                                top = top.max(m.score);
                                match_indices.extend(m.indices);
                            }
                        }
                        match_indices.sort_unstable();
                        match_indices.dedup();
                        best_score = Some(top);
                    }
                } else {
                    if let Some(m) = fuzzy_match_text(&query.text, &app.name) {
                        best_score = Some(m.score);
                        match_indices = m.indices;
                    }
                    if let Some(target) = &alias_target
                        && name_lower.contains(target)
                    {
                        let alias_score = 240.0;
                        if best_score.is_none_or(|s| alias_score > s) {
                            best_score = Some(alias_score);
                        }
                    }
                    if best_score.is_none()
                        && let Some(generic) = &app.generic_name
                        && let Some(m) = fuzzy_match_text(&query.text, generic)
                    {
                        best_score = Some(m.score * 0.65);
                    }
                }

                let Some(score) = best_score else {
                    continue;
                };

                let subtitle = app
                    .generic_name
                    .clone()
                    .unwrap_or_else(|| app.executable.display().to_string());

                let actions = vec![
                    ResultAction {
                        id: "launch".to_string(),
                        label: "Open Application".to_string(),
                        shortcut_hint: Some("Enter".to_string()),
                        requires_confirmation: false,
                        is_destructive: false,
                        kind: ActionKind::LaunchApp {
                            executable: app.executable.clone(),
                            args: app.args.clone(),
                            working_dir: app.working_dir.clone(),
                            run_as_admin: false,
                        },
                    },
                    ResultAction {
                        id: "launch_admin".to_string(),
                        label: "Run as Administrator".to_string(),
                        shortcut_hint: Some("Ctrl+Shift+Enter".to_string()),
                        requires_confirmation: true,
                        is_destructive: false,
                        kind: ActionKind::LaunchApp {
                            executable: app.executable.clone(),
                            args: app.args.clone(),
                            working_dir: app.working_dir.clone(),
                            run_as_admin: true,
                        },
                    },
                    ResultAction {
                        id: "reveal".to_string(),
                        label: "Reveal Shortcut / Binary".to_string(),
                        shortcut_hint: Some("Ctrl+R".to_string()),
                        requires_confirmation: false,
                        is_destructive: false,
                        kind: ActionKind::RevealInFileManager {
                            path: app.source_path.clone(),
                        },
                    },
                    ResultAction {
                        id: "copy_path".to_string(),
                        label: "Copy Executable Path".to_string(),
                        shortcut_hint: Some("Ctrl+C".to_string()),
                        requires_confirmation: false,
                        is_destructive: false,
                        kind: ActionKind::CopyText {
                            text: app.executable.display().to_string(),
                        },
                    },
                ];

                let icon_path = if cfg!(windows) {
                    Some(app.source_path.clone())
                } else {
                    app.icon_hint
                        .as_deref()
                        .map(std::path::PathBuf::from)
                        .or_else(|| Some(app.executable.clone()))
                };

                results.push(SearchResult {
                    provider_id: "apps".to_string(),
                    result_id: app.id.clone(),
                    title: app.name.clone(),
                    description: subtitle,
                    icon: IconHint::App { path: icon_path },
                    category: ResultCategory::Application,
                    relevance_score: score + (ctx.app_priority as f64),
                    usage_score: 0.0,
                    uri_or_payload: app.executable.display().to_string(),
                    title_match_indices: match_indices,
                    actions,
                    preview: None,
                    intelli_info: None,
                });
            }

            results.sort_by(|a, b| {
                b.relevance_score
                    .total_cmp(&a.relevance_score)
                    .then_with(|| a.title.cmp(&b.title))
            });
            let browse_all_apps = (q_lower.is_empty()
                && matches!(query.category, CategoryFilter::All | CategoryFilter::Apps))
                || query.category == CategoryFilter::Apps;
            if !browse_all_apps {
                results.truncate(ctx.max_results);
            }
            results
        })
    }
}
