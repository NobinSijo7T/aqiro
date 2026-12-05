use aqiro_ai::{AiModelInfo, WebCitation};
use aqiro_core::{
    ActionKind, AiProviderKind, AppConfig, CategoryFilter, ClipboardEntry, ClipboardEntryKind,
    FilePreviewInfo, IconHint, IntelliIndexingStage, IntelliMatchInfo, IntelliStatsSnapshot,
    LayoutDensity, PatternStyle, ResultAction, ResultCategory, SearchMode, SearchResult,
    WebSearchEngine,
};
use aqiro_indexer::IndexStats;
use aqiro_theme::{BuiltinThemeId, ThemeRegistry};
use aqiro_ui::ai_state::{AiRuntimeUiState, AiTurn, SecretUiState};
use aqiro_ui::assets::BrandAssets;
use aqiro_ui::fonts::install_editorial_fonts;
use aqiro_ui::onboarding::{OnboardingState, OnboardingStep, render_onboarding_view};
use aqiro_ui::theme::ThemePalette;
use aqiro_ui::views::clipboard::{ClipboardFilter, ClipboardUiState};
use aqiro_ui::views::launcher::{LauncherUiCommand, LauncherViewState, render_launcher_view};
use aqiro_ui::views::settings::{SettingsTab, SettingsViewState, render_settings_view};
use aqiro_ui::views::theme_studio::ThemeStudioUiState;
use aqiro_ui::views::updates::{
    UpdateDownloadState, UpdateUiAction, UpdateUiState, render_update_modals,
    render_update_notification_banner, render_updates_settings_tab,
};
use egui::{Event, Key, Modifiers, RawInput};
use std::path::PathBuf;

#[test]
fn renders_launcher_modes_and_settings_frames_cleanly() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    let update_state = UpdateUiState::default();
    let palette = ThemePalette::from_config(&cfg, &ctx);

    let sample_results = vec![SearchResult {
        provider_id: "files".to_string(),
        result_id: "/tmp/annual_report_2026.pdf".to_string(),
        title: "annual_report_2026.pdf".to_string(),
        description: "/tmp — 1.2 MB".to_string(),
        icon: IconHint::File {
            extension: Some("pdf".to_string()),
        },
        category: ResultCategory::Document,
        relevance_score: 180.0,
        usage_score: 20.0,
        uri_or_payload: "/tmp/annual_report_2026.pdf".to_string(),
        title_match_indices: vec![0, 1, 7, 8, 9],
        actions: vec![ResultAction {
            id: "open".to_string(),
            label: "Open File".to_string(),
            shortcut_hint: Some("Enter".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::OpenPath {
                path: PathBuf::from("/tmp/annual_report_2026.pdf"),
            },
        }],
        preview: Some(FilePreviewInfo {
            path: PathBuf::from("/tmp/annual_report_2026.pdf"),
            size_bytes: 1_250_000,
            modified_epoch_secs: 1_796_000_000,
            extension: Some("pdf".to_string()),
            is_dir: false,
        }),
        intelli_info: None,
    }];

    let mut query = "report".to_string();
    let mut selected = 0_usize;
    let mut show_actions = false;
    let mut request_focus = true;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let mut assets = BrandAssets::default();
    let mut secrets_ui = SecretUiState::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();
    let ai_state = AiRuntimeUiState {
        groq_models: vec![AiModelInfo {
            provider: AiProviderKind::Groq,
            id: "llama-3.3-70b-versatile".to_string(),
            display_name: "llama-3.3-70b-versatile".to_string(),
            context_window: Some(131072),
            supports_chat: true,
            available: true,
        }],
        ollama_models: vec![],
        models_loading: false,
        models_error: None,
        turns: vec![
            AiTurn {
                question: "Summarize Rust traits".to_string(),
                provider: AiProviderKind::Groq,
                model: "llama-3.3-70b-versatile".to_string(),
                web_grounded: true,
                answer: "## Traits\n- **Shared behavior** and ** ** clean wrapping.\n1. **[Rust Book](https://doc.rust-lang.org/book/ch10-02-traits.html)** - very long headline with a long URL https://example.com/very-long-article-slug/that-must-wrap-cleanly-without-horizontal-scroll-overflow\n```rust\ntrait Search { fn run(&self); }\n```\n| Feature | Support |\n|---|---|\n| Bold | Yes |\n".to_string(),
                citations: vec![WebCitation {
                    index: 1,
                    title: "Traits - The Rust Programming Language".to_string(),
                    url: "https://doc.rust-lang.org/book/ch10-02-traits.html".to_string(),
                    domain: "doc.rust-lang.org".to_string(),
                    snippet: "Defining Shared Behavior with traits.".to_string(),
                }],
                is_streaming: false,
                is_searching_web: false,
                error: None,
                missing_groq_key: false,
                missing_serpapi_key: false,
                web_search_failed: false,
            },
            AiTurn {
                question: "Give me a follow-up example across multiple turns in the same chat with a reasonably long prompt string that also wraps properly.".to_string(),
                provider: AiProviderKind::Groq,
                model: "llama-3.3-70b-versatile".to_string(),
                web_grounded: false,
                answer: "Here is a **follow-up** with *italic* and `inline_code` formatting plus a blockquote:\n> **Note:** Multiple conversations stay neatly aligned inside the panel width.".to_string(),
                citations: vec![],
                is_streaming: false,
                is_searching_web: false,
                error: None,
                missing_groq_key: false,
                missing_serpapi_key: false,
                web_search_failed: false,
            },
        ],
    };

    for (mode, engine) in [
        (SearchMode::Default, WebSearchEngine::Google),
        (SearchMode::SearchEngine, WebSearchEngine::Google),
        (SearchMode::SearchEngine, WebSearchEngine::Brave),
        (SearchMode::SearchEngine, WebSearchEngine::DuckDuckGo),
        (SearchMode::SearchEngine, WebSearchEngine::Bing),
        (SearchMode::Ai, WebSearchEngine::Google),
        (SearchMode::Clipboard, WebSearchEngine::Google),
    ] {
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let mut state = LauncherViewState {
                active_mode: mode,
                active_engine: engine,
                web_search_cfg: &cfg.web_search,
                ai_provider: AiProviderKind::Groq,
                active_ai_model: Some("llama-3.3-70b-versatile"),
                ai_web_search: true,
                show_ai_citations: true,
                groq_key_configured: true,
                serpapi_key_configured: true,
                ai_state: &ai_state,
                next_mode_shortcut: &cfg.hotkeys.next_mode,
                intelli_shortcut: "Ctrl+Shift+I",
                prev_mode_shortcut: &cfg.hotkeys.prev_mode,
                reduced_motion: true,
                pattern_cfg: &cfg.appearance.pattern,
                theme_default_pattern: PatternStyle::PaperGrain,
                query: &mut query,
                active_tab: CategoryFilter::All,
                results: &sample_results,
                selected_index: &mut selected,
                show_actions_drawer: &mut show_actions,
                show_preview_pane: true,
                show_category_tabs: true,
                density: LayoutDensity::Expanded,
                row_height: 46.0,
                icon_size: 26.0,
                last_elapsed_ms: 1.4,
                is_indexing: false,
                is_watching: true,
                indexed_files_count: 1000,
                discovered_apps_count: 35,
                hotkey_badge: "Portal: Alt+Space",
                status_banner: None,
                request_focus_input: &mut request_focus,
                intelli_search_enabled: false,
                intelli_stats: None,
                show_intelli_progress_details: false,
                intelli_progress_details: None,
                intelli_progress_tab: 0,
                intelli_progress_sort_by_extension: false,
                preview_cache_path: &mut preview_path,
                preview_cache_text: &mut preview_text,
                preview_cache_image: &mut preview_image,
                app_icons: &app_icons,
                brand_assets: &mut assets,
                clipboard: ClipboardUiState {
                    entries: &[],
                    filter: &mut clip_filter,
                    selected_index: &mut clip_sel,
                    ocr_busy_id: None,
                    ocr_last_elapsed_ms: None,
                    thumbnails: &mut clip_thumbs,
                },
                update_state: &update_state,
                background_image: None,
                background_image_opacity: 0.28,
            };
            let cmds = render_launcher_view(ui, &palette, &mut state);
            assert!(cmds.is_empty());
        });
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
    }

    // Verify Alt+Right focused shortcut cycles Default -> SearchEngine
    let alt_right_input = RawInput {
        focused: true,
        events: vec![Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }],
        ..Default::default()
    };
    let mut mode_out = ctx.run_ui(alt_right_input, |ui| {
        let mut state = LauncherViewState {
            active_mode: SearchMode::Default,
            active_engine: WebSearchEngine::Google,
            web_search_cfg: &cfg.web_search,
            ai_provider: AiProviderKind::Groq,
            active_ai_model: None,
            ai_web_search: false,
            show_ai_citations: true,
            groq_key_configured: false,
            serpapi_key_configured: false,
            ai_state: &ai_state,
            next_mode_shortcut: "Alt+Right",
            intelli_shortcut: "Ctrl+Shift+I",
            prev_mode_shortcut: "Alt+Left",
            reduced_motion: true,
            pattern_cfg: &cfg.appearance.pattern,
            theme_default_pattern: PatternStyle::PaperGrain,
            query: &mut query,
            active_tab: CategoryFilter::All,
            results: &sample_results,
            selected_index: &mut selected,
            show_actions_drawer: &mut show_actions,
            show_preview_pane: true,
            show_category_tabs: true,
            density: LayoutDensity::Expanded,
            row_height: 46.0,
            icon_size: 26.0,
            last_elapsed_ms: 1.4,
            is_indexing: false,
            is_watching: true,
            indexed_files_count: 1000,
            discovered_apps_count: 35,
            hotkey_badge: "Portal: Alt+Space",
            status_banner: None,
            request_focus_input: &mut request_focus,
            intelli_search_enabled: false,
            intelli_stats: None,
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            preview_cache_path: &mut preview_path,
            preview_cache_text: &mut preview_text,
            preview_cache_image: &mut preview_image,
            app_icons: &app_icons,
            brand_assets: &mut assets,
            clipboard: ClipboardUiState {
                entries: &[],
                filter: &mut clip_filter,
                selected_index: &mut clip_sel,
                ocr_busy_id: None,
                ocr_last_elapsed_ms: None,
                thumbnails: &mut clip_thumbs,
            },
            update_state: &update_state,
            background_image: None,
            background_image_opacity: 0.28,
        };
        let cmds = render_launcher_view(ui, &palette, &mut state);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, LauncherUiCommand::ModeSelected(SearchMode::SearchEngine)))
        );
    });
    mode_out.textures_delta.clear();

    let stats = IndexStats {
        total_entries: 1000,
        tantivy_docs: 1000,
        is_indexing: false,
        is_watching: true,
        incremental_updates: 4,
        last_indexed_epoch: None,
        indexed_roots: vec![],
    };
    let mut new_dir = String::new();
    let mut new_excl = String::new();
    let mut new_intelli_dir = String::new();
    let mut new_intelli_ext = String::new();
    let mut confirm_rebuild_intelli = false;
    let mut capturing_shortcut = None;
    let theme_registry = ThemeRegistry::new(None);
    let mut theme_studio_ui = ThemeStudioUiState::default();
    let intelli_stats = IntelliStatsSnapshot {
        stage: IntelliIndexingStage::Completed,
        total_indexed_documents: 42,
        ocr_jobs_completed: 8,
        semantic_chunks_created: 110,
        ..Default::default()
    };
    for mut tab in [
        SettingsTab::Appearance,
        SettingsTab::Layout,
        SettingsTab::Search,
        SettingsTab::Performance,
        SettingsTab::Ai,
        SettingsTab::Behavior,
        SettingsTab::Updates,
    ] {
        let mut settings_out = ctx.run_ui(RawInput::default(), |ui| {
            let mut s = SettingsViewState {
                config: &mut cfg,
                tab: &mut tab,
                new_dir_input: &mut new_dir,
                new_excl_input: &mut new_excl,
                new_intelli_dir_input: &mut new_intelli_dir,
                new_intelli_ext_input: &mut new_intelli_ext,
                confirm_rebuild_intelli: &mut confirm_rebuild_intelli,
                index_stats: &stats,
                intelli_stats: Some(&intelli_stats),
                intelli_models_available: (true, true),
                apps_count: 35,
                hotkey_status: "Active",
                mode_shortcut_status: None,
                capturing_shortcut: &mut capturing_shortcut,
                startup_status: None,
                secrets_ui: &mut secrets_ui,
                ai_state: &ai_state,
                brand_assets: &mut assets,
                theme_registry: &theme_registry,
                theme_studio: &mut theme_studio_ui,
                system_is_dark: false,
                update_state: &update_state,
            };
            let cmds = render_settings_view(ui, &palette, &mut s);
            assert!(cmds.is_empty());
        });
        assert!(!settings_out.shapes.is_empty());
        settings_out.textures_delta.clear();
    }

    // Verify Dark Editorial mode also renders cleanly
    cfg.appearance.theme = aqiro_core::ThemeMode::Dark;
    let dark_palette = ThemePalette::from_config(&cfg, &ctx);
    assert!(dark_palette.is_dark);
    let mut dark_out = ctx.run_ui(RawInput::default(), |ui| {
        let mut state = LauncherViewState {
            active_mode: SearchMode::Default,
            active_engine: WebSearchEngine::Google,
            web_search_cfg: &cfg.web_search,
            ai_provider: AiProviderKind::Groq,
            active_ai_model: None,
            ai_web_search: false,
            show_ai_citations: true,
            groq_key_configured: false,
            serpapi_key_configured: false,
            ai_state: &ai_state,
            next_mode_shortcut: "Alt+Right",
            intelli_shortcut: "Ctrl+Shift+I",
            prev_mode_shortcut: "Alt+Left",
            reduced_motion: true,
            pattern_cfg: &cfg.appearance.pattern,
            theme_default_pattern: PatternStyle::PaperGrain,
            query: &mut query,
            active_tab: CategoryFilter::All,
            results: &sample_results,
            selected_index: &mut selected,
            show_actions_drawer: &mut show_actions,
            show_preview_pane: true,
            show_category_tabs: true,
            density: LayoutDensity::Expanded,
            row_height: 54.0,
            icon_size: 24.0,
            last_elapsed_ms: 1.4,
            is_indexing: false,
            is_watching: true,
            indexed_files_count: 1000,
            discovered_apps_count: 35,
            hotkey_badge: "Portal: Alt+Space",
            status_banner: None,
            request_focus_input: &mut request_focus,
            intelli_search_enabled: false,
            intelli_stats: None,
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            preview_cache_path: &mut preview_path,
            preview_cache_text: &mut preview_text,
            preview_cache_image: &mut preview_image,
            app_icons: &app_icons,
            brand_assets: &mut assets,
            clipboard: ClipboardUiState {
                entries: &[],
                filter: &mut clip_filter,
                selected_index: &mut clip_sel,
                ocr_busy_id: None,
                ocr_last_elapsed_ms: None,
                thumbnails: &mut clip_thumbs,
            },
            update_state: &update_state,
            background_image: None,
            background_image_opacity: 0.28,
        };
        let cmds = render_launcher_view(ui, &dark_palette, &mut state);
        assert!(cmds.is_empty());
    });
    assert!(!dark_out.shapes.is_empty());
    dark_out.textures_delta.clear();
}

#[test]
fn renders_all_onboarding_screens_and_assets_cleanly() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    let mut state = OnboardingState::from_config(&cfg);
    let mut assets = BrandAssets::default();
    let mut secrets_ui = SecretUiState::default();
    let ai_state = AiRuntimeUiState::default();
    let theme_registry = ThemeRegistry::new(None);

    assert!(assets.bg_texture(&ctx).is_some());
    assert!(assets.logo_texture(&ctx).is_some());
    for engine in WebSearchEngine::ALL {
        assert!(
            assets.search_engine_texture(&ctx, engine).is_some(),
            "missing texture for {:?}",
            engine
        );
    }

    let raw = || RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(920.0, 600.0),
        )),
        ..Default::default()
    };

    // Welcome (normal + reduced motion + explore overlay)
    for (reduced, explore) in [(false, false), (true, false), (true, true)] {
        state.step = OnboardingStep::Welcome;
        state.explore_open = explore;
        let palette = ThemePalette::from_config(&cfg, &ctx);
        let mut out = ctx.run_ui(raw(), |ui| {
            let cmds = render_onboarding_view(
                ui,
                &palette,
                &mut cfg,
                &mut state,
                &mut assets,
                reduced,
                "Active global shortcut: Alt+Space",
                &mut secrets_ui,
                &ai_state,
                &theme_registry,
                false,
            );
            assert!(cmds.is_empty());
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }

    // Remaining steps (Startup .. Ready)
    for step in [
        OnboardingStep::Startup,
        OnboardingStep::SearchScope,
        OnboardingStep::SearchEngine,
        OnboardingStep::AiSetup,
        OnboardingStep::WebGrounding,
        OnboardingStep::SearchModes,
        OnboardingStep::Personalize,
        OnboardingStep::Updates,
        OnboardingStep::Ready,
    ] {
        state.step = step;
        state.explore_open = false;
        let palette = ThemePalette::from_config(&cfg, &ctx);
        let mut out = ctx.run_ui(raw(), |ui| {
            let cmds = render_onboarding_view(
                ui,
                &palette,
                &mut cfg,
                &mut state,
                &mut assets,
                true,
                "Active global shortcut: Alt+Space",
                &mut secrets_ui,
                &ai_state,
                &theme_registry,
                false,
            );
            assert!(cmds.is_empty());
        });
        assert!(!out.shapes.is_empty());

        fn collect_text_bounds(shape: &egui::Shape, out_bounds: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    out_bounds.push((t.galley.text().to_string(), r));
                }
                egui::Shape::Vec(children) => {
                    for c in children {
                        collect_text_bounds(c, out_bounds);
                    }
                }
                _ => {}
            }
        }

        let mut text_bounds = Vec::new();
        for cs in &out.shapes {
            collect_text_bounds(&cs.shape, &mut text_bounds);
        }
        if step == OnboardingStep::AiSetup {
            let ollama = text_bounds
                .iter()
                .find(|(t, _)| t.contains("Ollama Local"))
                .expect("Ollama card text rendered");
            assert!(
                ollama.1.max.x <= 900.0,
                "Ollama Local card overflowed right edge: {:?}",
                ollama.1
            );
            let get_key = text_bounds
                .iter()
                .find(|(t, _)| t.contains("GET FREE API KEY"))
                .expect("GET FREE API KEY button rendered");
            assert!(
                get_key.1.max.x <= 900.0,
                "GET FREE API KEY overflowed right edge: {:?}",
                get_key.1
            );
        }
        if step == OnboardingStep::Ready {
            let shortcut_preview = text_bounds
                .iter()
                .rfind(|(t, _)| t.contains("ALT+SPACE"))
                .expect("Ready launcher bar shortcut rendered");
            assert!(
                shortcut_preview.1.max.y <= 530.0,
                "Ready shortcut bar overlapped bottom footer (>= 534): {:?}",
                shortcut_preview.1
            );
        }

        out.textures_delta.clear();
    }

    // Also verify Ollama selected state on AiSetup stays cleanly bounded
    cfg.ai.provider = AiProviderKind::Ollama;
    state.step = OnboardingStep::AiSetup;
    let palette = ThemePalette::from_config(&cfg, &ctx);
    let mut ollama_out = ctx.run_ui(raw(), |ui| {
        let _ = render_onboarding_view(
            ui,
            &palette,
            &mut cfg,
            &mut state,
            &mut assets,
            true,
            "Active global shortcut: Alt+Space",
            &mut secrets_ui,
            &ai_state,
            &theme_registry,
            false,
        );
    });
    assert!(!ollama_out.shapes.is_empty());
    ollama_out.textures_delta.clear();

    assets.release_onboarding_bg();
}

#[test]
fn renders_all_five_japanese_themes_light_and_dark_and_adaptive() {
    use aqiro_core::{AdaptiveIntensity, AdaptiveMode, AdaptiveScope};
    use aqiro_theme::{AdaptivePaletteGenerator, ThemeManager, builtin_theme};

    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    let registry = ThemeRegistry::new(None);
    let manager = ThemeManager::new(ThemeRegistry::new(None));
    assert_eq!(registry.all_themes().len(), 6);

    let ai_state = AiRuntimeUiState::default();
    let mut query = "kyoto".to_string();
    let mut selected = 0usize;
    let mut show_actions = false;
    let mut request_focus = false;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let update_state = UpdateUiState::default();
    let mut assets = BrandAssets::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();

    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64u32 {
        for x in 0..64u32 {
            rgba.extend_from_slice(&[(x * 3) as u8, 120, (y * 3) as u8, 255]);
        }
    }
    let wallpaper_palette = aqiro_theme::extract_palette_from_rgba(&rgba, 64, 64).unwrap();

    for id in BuiltinThemeId::JAPANESE {
        let def = builtin_theme(id);
        for &dark in &[false, true] {
            cfg.appearance.active_theme_id = id.id().to_string();
            cfg.appearance.theme = if dark {
                aqiro_core::ThemeMode::Dark
            } else {
                aqiro_core::ThemeMode::Light
            };
            cfg.appearance.pattern.enabled = true;
            cfg.appearance.pattern.style = PatternStyle::ThemeDefault;
            cfg.appearance.adaptive.enabled = true;
            cfg.appearance.adaptive.mode = AdaptiveMode::AutoAdapt;
            cfg.appearance.adaptive.intensity = AdaptiveIntensity::Balanced;
            cfg.appearance.adaptive.scope = AdaptiveScope::UiAndWallpaperTint;

            let base_tokens = manager.resolve_base_tokens(&cfg.appearance, dark);
            let adaptive = AdaptivePaletteGenerator::generate(
                &base_tokens,
                &wallpaper_palette,
                "synthetic://gradient",
                "Synthetic",
                AdaptiveIntensity::Balanced,
                AdaptiveScope::UiAndWallpaperTint,
            );
            let palette = ThemePalette::from_tokens(adaptive.tokens, cfg.appearance.font_size);

            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                let mut state = LauncherViewState {
                    active_mode: SearchMode::Default,
                    active_engine: WebSearchEngine::Google,
                    web_search_cfg: &cfg.web_search,
                    ai_provider: AiProviderKind::Groq,
                    active_ai_model: None,
                    ai_web_search: false,
                    show_ai_citations: true,
                    groq_key_configured: false,
                    serpapi_key_configured: false,
                    ai_state: &ai_state,
                    next_mode_shortcut: "Alt+Right",
                    intelli_shortcut: "Ctrl+Shift+I",
                    prev_mode_shortcut: "Alt+Left",
                    reduced_motion: false,
                    pattern_cfg: &cfg.appearance.pattern,
                    theme_default_pattern: def.default_pattern,
                    query: &mut query,
                    active_tab: CategoryFilter::All,
                    results: &[],
                    selected_index: &mut selected,
                    show_actions_drawer: &mut show_actions,
                    show_preview_pane: true,
                    show_category_tabs: true,
                    density: LayoutDensity::Expanded,
                    row_height: 46.0,
                    icon_size: 26.0,
                    last_elapsed_ms: 0.5,
                    is_indexing: false,
                    is_watching: true,
                    indexed_files_count: 10,
                    discovered_apps_count: 5,
                    hotkey_badge: "Alt+Space",
                    status_banner: None,
                    request_focus_input: &mut request_focus,
                    intelli_search_enabled: false,
                    intelli_stats: None,
                    show_intelli_progress_details: false,
                    intelli_progress_details: None,
                    intelli_progress_tab: 0,
                    intelli_progress_sort_by_extension: false,
                    preview_cache_path: &mut preview_path,
                    preview_cache_text: &mut preview_text,
                    preview_cache_image: &mut preview_image,
                    app_icons: &app_icons,
                    brand_assets: &mut assets,
                    clipboard: ClipboardUiState {
                        entries: &[],
                        filter: &mut clip_filter,
                        selected_index: &mut clip_sel,
                        ocr_busy_id: None,
                        ocr_last_elapsed_ms: None,
                        thumbnails: &mut clip_thumbs,
                    },
                    update_state: &update_state,
                    background_image: None,
                    background_image_opacity: 0.28,
                };
                let _ = render_launcher_view(ui, &palette, &mut state);
            });
            assert!(!out.shapes.is_empty());
            out.textures_delta.clear();
        }
    }

    for style in PatternStyle::CONCRETE {
        cfg.appearance.pattern.style = style;
        let palette = ThemePalette::from_config(&cfg, &ctx);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let mut state = LauncherViewState {
                active_mode: SearchMode::Default,
                active_engine: WebSearchEngine::Google,
                web_search_cfg: &cfg.web_search,
                ai_provider: AiProviderKind::Groq,
                active_ai_model: None,
                ai_web_search: false,
                show_ai_citations: true,
                groq_key_configured: false,
                serpapi_key_configured: false,
                ai_state: &ai_state,
                next_mode_shortcut: "Alt+Right",
                intelli_shortcut: "Ctrl+Shift+I",
                prev_mode_shortcut: "Alt+Left",
                reduced_motion: false,
                pattern_cfg: &cfg.appearance.pattern,
                theme_default_pattern: PatternStyle::Seigaiha,
                query: &mut query,
                active_tab: CategoryFilter::All,
                results: &[],
                selected_index: &mut selected,
                show_actions_drawer: &mut show_actions,
                show_preview_pane: true,
                show_category_tabs: true,
                density: LayoutDensity::Expanded,
                row_height: 46.0,
                icon_size: 26.0,
                last_elapsed_ms: 0.5,
                is_indexing: false,
                is_watching: true,
                indexed_files_count: 10,
                discovered_apps_count: 5,
                hotkey_badge: "Alt+Space",
                status_banner: None,
                request_focus_input: &mut request_focus,
                intelli_search_enabled: false,
                intelli_stats: None,
                show_intelli_progress_details: false,
                intelli_progress_details: None,
                intelli_progress_tab: 0,
                intelli_progress_sort_by_extension: false,
                preview_cache_path: &mut preview_path,
                preview_cache_text: &mut preview_text,
                preview_cache_image: &mut preview_image,
                app_icons: &app_icons,
                brand_assets: &mut assets,
                clipboard: ClipboardUiState {
                    entries: &[],
                    filter: &mut clip_filter,
                    selected_index: &mut clip_sel,
                    ocr_busy_id: None,
                    ocr_last_elapsed_ms: None,
                    thumbnails: &mut clip_thumbs,
                },
                update_state: &update_state,
                background_image: None,
                background_image_opacity: 0.28,
            };
            let _ = render_launcher_view(ui, &palette, &mut state);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }
}

#[test]
fn settings_layout_sliders_opacity_and_zero_radius_apply_end_to_end() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);

    let mut cfg = AppConfig::default();
    cfg.appearance.active_theme_id = "mochi_bloom".to_string();
    cfg.appearance.border_radius = 0.0;
    cfg.appearance.opacity = 0.72;
    cfg.appearance.font_size = 18.0;
    cfg.appearance.icon_size = 32.0;
    cfg.layout.row_height = 68.0;

    let palette = ThemePalette::from_config(&cfg, &ctx);
    assert_eq!(palette.font_size, 18.0);
    assert_eq!(palette.tokens.effect.corner_radius, 0.0);
    assert!(
        palette.canvas.a() < 210,
        "opacity 0.72 should produce translucent canvas alpha, got {}",
        palette.canvas.a()
    );

    let sample_results = vec![SearchResult {
        provider_id: "files".to_string(),
        result_id: "/tmp/sample.txt".to_string(),
        title: "sample.txt".to_string(),
        description: "/tmp — 12 B".to_string(),
        icon: IconHint::File {
            extension: Some("txt".to_string()),
        },
        category: ResultCategory::Document,
        relevance_score: 120.0,
        usage_score: 5.0,
        uri_or_payload: "/tmp/sample.txt".to_string(),
        title_match_indices: vec![0, 1],
        actions: vec![ResultAction {
            id: "open".to_string(),
            label: "Open".to_string(),
            shortcut_hint: Some("Enter".to_string()),
            requires_confirmation: false,
            is_destructive: false,
            kind: ActionKind::OpenPath {
                path: PathBuf::from("/tmp/sample.txt"),
            },
        }],
        preview: None,
        intelli_info: None,
    }];

    let mut query = "sample".to_string();
    let mut selected = 0_usize;
    let mut show_actions = false;
    let mut request_focus = false;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let mut assets = BrandAssets::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();
    let ai_state = AiRuntimeUiState::default();
    let update_state = UpdateUiState::default();

    for (density, row_height, icon_size) in [
        (LayoutDensity::Compact, 38.0_f32, 20.0_f32),
        (LayoutDensity::Expanded, 68.0_f32, 32.0_f32),
    ] {
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let mut state = LauncherViewState {
                active_mode: SearchMode::Default,
                active_engine: WebSearchEngine::Google,
                web_search_cfg: &cfg.web_search,
                ai_provider: AiProviderKind::Groq,
                active_ai_model: None,
                ai_web_search: false,
                show_ai_citations: true,
                groq_key_configured: false,
                serpapi_key_configured: false,
                ai_state: &ai_state,
                next_mode_shortcut: "Alt+Right",
                intelli_shortcut: "Ctrl+Shift+I",
                prev_mode_shortcut: "Alt+Left",
                reduced_motion: true,
                pattern_cfg: &cfg.appearance.pattern,
                theme_default_pattern: PatternStyle::Seigaiha,
                query: &mut query,
                active_tab: CategoryFilter::All,
                results: &sample_results,
                selected_index: &mut selected,
                show_actions_drawer: &mut show_actions,
                show_preview_pane: false,
                show_category_tabs: true,
                density,
                row_height,
                icon_size,
                last_elapsed_ms: 0.4,
                is_indexing: false,
                is_watching: true,
                indexed_files_count: 1,
                discovered_apps_count: 0,
                hotkey_badge: "Alt+Space",
                status_banner: None,
                request_focus_input: &mut request_focus,
                intelli_search_enabled: false,
                intelli_stats: None,
                show_intelli_progress_details: false,
                intelli_progress_details: None,
                intelli_progress_tab: 0,
                intelli_progress_sort_by_extension: false,
                preview_cache_path: &mut preview_path,
                preview_cache_text: &mut preview_text,
                preview_cache_image: &mut preview_image,
                app_icons: &app_icons,
                brand_assets: &mut assets,
                clipboard: ClipboardUiState {
                    entries: &[],
                    filter: &mut clip_filter,
                    selected_index: &mut clip_sel,
                    ocr_busy_id: None,
                    ocr_last_elapsed_ms: None,
                    thumbnails: &mut clip_thumbs,
                },
                update_state: &update_state,
                background_image: None,
                background_image_opacity: 0.28,
            };
            let _ = render_launcher_view(ui, &palette, &mut state);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }
}

#[test]
fn renders_clipboard_mode_with_screenshots_and_paste_key() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let cfg = AppConfig::default();
    let palette = ThemePalette::from_config(&cfg, &ctx);

    let tmp_png = std::env::temp_dir().join(format!("aqiro-clip-ui-{}.png", std::process::id()));
    let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([220, 80, 50, 255]));
    img.save(&tmp_png).expect("save temp png");

    let entries = vec![
        ClipboardEntry {
            id: 101,
            kind: ClipboardEntryKind::Image,
            content_hash: "img101".to_string(),
            text_content: None,
            image_path: Some(tmp_png.clone()),
            image_width: 16,
            image_height: 16,
            extracted_text: Some("Detected Screenshot Line".to_string()),
            pinned: true,
            created_epoch_secs: 1_796_280_000,
            last_used_epoch_secs: 1_796_280_000,
        },
        ClipboardEntry {
            id: 102,
            kind: ClipboardEntryKind::Text,
            content_hash: "txt102".to_string(),
            text_content: Some("Copied URL https://example.com".to_string()),
            image_path: None,
            image_width: 0,
            image_height: 0,
            extracted_text: None,
            pinned: false,
            created_epoch_secs: 1_796_279_900,
            last_used_epoch_secs: 1_796_279_900,
        },
    ];

    let mut query = String::new();
    let mut selected = 0usize;
    let mut show_actions = false;
    let mut request_focus = false;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let update_state = UpdateUiState::default();
    let mut assets = BrandAssets::default();
    let ai_state = AiRuntimeUiState::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();

    let enter_input = RawInput {
        focused: true,
        events: vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };

    let mut out = ctx.run_ui(enter_input, |ui| {
        let mut state = LauncherViewState {
            active_mode: SearchMode::Clipboard,
            active_engine: WebSearchEngine::Google,
            web_search_cfg: &cfg.web_search,
            ai_provider: AiProviderKind::Groq,
            active_ai_model: None,
            ai_web_search: false,
            show_ai_citations: true,
            groq_key_configured: false,
            serpapi_key_configured: false,
            ai_state: &ai_state,
            next_mode_shortcut: "Alt+Right",
            intelli_shortcut: "Ctrl+Shift+I",
            prev_mode_shortcut: "Alt+Left",
            reduced_motion: true,
            pattern_cfg: &cfg.appearance.pattern,
            theme_default_pattern: PatternStyle::PaperGrain,
            query: &mut query,
            active_tab: CategoryFilter::All,
            results: &[],
            selected_index: &mut selected,
            show_actions_drawer: &mut show_actions,
            show_preview_pane: true,
            show_category_tabs: true,
            density: LayoutDensity::Expanded,
            row_height: 54.0,
            icon_size: 24.0,
            last_elapsed_ms: 0.2,
            is_indexing: false,
            is_watching: true,
            indexed_files_count: 10,
            discovered_apps_count: 5,
            hotkey_badge: "Alt+Space",
            status_banner: None,
            request_focus_input: &mut request_focus,
            intelli_search_enabled: false,
            intelli_stats: None,
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            preview_cache_path: &mut preview_path,
            preview_cache_text: &mut preview_text,
            preview_cache_image: &mut preview_image,
            app_icons: &app_icons,
            brand_assets: &mut assets,
            clipboard: ClipboardUiState {
                entries: &entries,
                filter: &mut clip_filter,
                selected_index: &mut clip_sel,
                ocr_busy_id: None,
                ocr_last_elapsed_ms: Some((101, 42)),
                thumbnails: &mut clip_thumbs,
            },
            update_state: &update_state,
            background_image: None,
            background_image_opacity: 0.28,
        };
        let cmds = render_launcher_view(ui, &palette, &mut state);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, LauncherUiCommand::ClipboardPasteItem(101))),
            "Enter on selected clipboard screenshot should emit ClipboardPasteItem(101)"
        );
    });
    assert!(!out.shapes.is_empty());
    out.textures_delta.clear();
    let _ = std::fs::remove_file(&tmp_png);
}

#[test]
fn renders_intelli_search_badges_snippets_and_performance_settings() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    cfg.intelli.enabled = true;
    let palette = ThemePalette::from_config(&cfg, &ctx);

    let results = vec![SearchResult {
        provider_id: "intelli".to_string(),
        result_id: "/tmp/scanned_invoice.pdf".to_string(),
        title: "scanned_invoice.pdf".to_string(),
        description: "Matched content · Page 2".to_string(),
        icon: IconHint::File {
            extension: Some("pdf".to_string()),
        },
        category: ResultCategory::Document,
        relevance_score: 140.0,
        usage_score: 10.0,
        uri_or_payload: "/tmp/scanned_invoice.pdf".to_string(),
        title_match_indices: vec![],
        actions: vec![],
        preview: Some(FilePreviewInfo {
            path: PathBuf::from("/tmp/scanned_invoice.pdf"),
            size_bytes: 84_000,
            modified_epoch_secs: 1_796_000_000,
            extension: Some("pdf".to_string()),
            is_dir: false,
        }),
        intelli_info: Some(IntelliMatchInfo {
            badges: vec!["OCR MATCH".to_string(), "PDF MATCH".to_string()],
            snippet: "Invoice #88412 total due USD 490.00".to_string(),
            page_number: Some(2),
            line_number: None,
            extracted_preview: Some("Invoice #88412 total due USD 490.00".to_string()),
        }),
    }];

    let stats = IntelliStatsSnapshot {
        stage: IntelliIndexingStage::ProcessingOcr,
        total_indexed_documents: 12,
        ocr_jobs_completed: 4,
        semantic_chunks_created: 36,
        ocr_model_loaded: true,
        semantic_model_loaded: true,
        ..Default::default()
    };
    let mut query = "invoice 88412".to_string();
    let mut selected = 0usize;
    let mut show_actions = false;
    let mut request_focus = false;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let update_state = UpdateUiState::default();
    let mut assets = BrandAssets::default();
    let ai_state = AiRuntimeUiState::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();

    let mut out = ctx.run_ui(RawInput::default(), |ui| {
        let mut state = LauncherViewState {
            active_mode: SearchMode::Default,
            active_engine: WebSearchEngine::Google,
            web_search_cfg: &cfg.web_search,
            ai_provider: AiProviderKind::Groq,
            active_ai_model: None,
            ai_web_search: false,
            show_ai_citations: true,
            groq_key_configured: false,
            serpapi_key_configured: false,
            ai_state: &ai_state,
            next_mode_shortcut: "Alt+Right",
            intelli_shortcut: "Ctrl+Shift+I",
            prev_mode_shortcut: "Alt+Left",
            reduced_motion: true,
            pattern_cfg: &cfg.appearance.pattern,
            theme_default_pattern: PatternStyle::PaperGrain,
            query: &mut query,
            active_tab: CategoryFilter::All,
            results: &results,
            selected_index: &mut selected,
            show_actions_drawer: &mut show_actions,
            show_preview_pane: true,
            show_category_tabs: true,
            density: LayoutDensity::Expanded,
            row_height: 48.0,
            icon_size: 24.0,
            last_elapsed_ms: 2.1,
            is_indexing: false,
            is_watching: true,
            indexed_files_count: 100,
            discovered_apps_count: 20,
            hotkey_badge: "Alt+Space",
            status_banner: None,
            request_focus_input: &mut request_focus,
            intelli_search_enabled: true,
            intelli_stats: Some(&stats),
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            preview_cache_path: &mut preview_path,
            preview_cache_text: &mut preview_text,
            preview_cache_image: &mut preview_image,
            app_icons: &app_icons,
            brand_assets: &mut assets,
            clipboard: ClipboardUiState {
                entries: &[],
                filter: &mut clip_filter,
                selected_index: &mut clip_sel,
                ocr_busy_id: None,
                ocr_last_elapsed_ms: None,
                thumbnails: &mut clip_thumbs,
            },
            update_state: &update_state,
            background_image: None,
            background_image_opacity: 0.28,
        };
        let cmds = render_launcher_view(ui, &palette, &mut state);
        assert!(cmds.is_empty());
    });
    assert!(!out.shapes.is_empty());
    out.textures_delta.clear();

    assert!(
        aqiro_core::IntelliSearchConfig::default()
            .indexed_directories
            .is_empty(),
        "IntelliSearchConfig must default to empty opt-in folder list for minimal idle RAM"
    );
}

#[test]
fn renders_update_onboarding_settings_and_platform_notifications() {
    use aqiro_updater::{
        InstallKind, LinuxPackageKind, ReleaseAsset, ReleaseMetadata, TargetPlatform,
        UpdateNotification,
    };

    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    let palette = ThemePalette::from_config(&cfg, &ctx);

    let win_notif = UpdateNotification {
        current_version: "1.0.0".to_string(),
        available_version: "1.1.0".to_string(),
        channel: aqiro_core::UpdateChannel::Stable,
        is_prerelease: false,
        published_at: "2026-12-03T12:00:00Z".to_string(),
        release_notes: "Faster startup and Windows installer support.".to_string(),
        release_notes_summary: "Faster startup and Windows installer support.".to_string(),
        release_page_url: "https://github.com/NobinSijo7T/aqiro/releases/tag/v1.1.0".to_string(),
        notes_url: "https://github.com/NobinSijo7T/aqiro/releases/tag/v1.1.0".to_string(),
        recommended_asset: Some(ReleaseAsset {
            name: "AQIRO-Setup-1.1.0-x64.exe".to_string(),
            download_url: "https://github.com/NobinSijo7T/aqiro/releases/download/v1.1.0/AQIRO-Setup-1.1.0-x64.exe".to_string(),
            size_bytes: 66_000_000,
            sha256: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        }),
        install_kind: InstallKind::WindowsInstaller,
        platform: TargetPlatform::Windows,
        guidance_message: "Installer ready".to_string(),
        download_size_bytes: Some(66_000_000),
        expected_sha256: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
    };

    let mut win_state = UpdateUiState {
        latest_release: Some(ReleaseMetadata {
            tag_name: "v1.1.0".to_string(),
            version: "1.1.0".to_string(),
            is_prerelease: false,
            is_draft: false,
            published_at: "2026-12-03T12:00:00Z".to_string(),
            release_notes: "Detailed notes".to_string(),
            html_url: "https://github.com/NobinSijo7T/aqiro/releases/tag/v1.1.0".to_string(),
            assets: vec![],
            checksums: Default::default(),
        }),
        active_notification: Some(win_notif),
        download_state: UpdateDownloadState::ReadyToInstall {
            version: "1.1.0".to_string(),
            installer_path: PathBuf::from(r"C:\Temp\AQIRO-Setup-1.1.0-x64.exe"),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
        },
        show_release_notes_modal: true,
        confirm_install_modal: true,
        install_kind: InstallKind::WindowsInstaller,
        ..Default::default()
    };

    let mut out_win = ctx.run_ui(RawInput::default(), |ui| {
        let banner_cmds = render_update_notification_banner(ui, &palette, &win_state, true);
        assert!(banner_cmds.is_empty());
        let tab_cmds =
            render_updates_settings_tab(ui, &palette, &mut cfg.updates, &win_state, true);
        assert!(tab_cmds.is_empty());
        let modal_cmds = render_update_modals(ui.ctx(), &palette, &win_state, true);
        assert!(modal_cmds.is_empty());
    });
    assert!(!out_win.shapes.is_empty());
    out_win.textures_delta.clear();

    win_state.download_state = UpdateDownloadState::Idle;
    win_state.install_kind = InstallKind::Linux(LinuxPackageKind::Rpm);
    if let Some(n) = &mut win_state.active_notification {
        n.platform = TargetPlatform::Linux;
        n.install_kind = InstallKind::Linux(LinuxPackageKind::Rpm);
        n.guidance_message =
            "Detected Fedora/RPM (.rpm) installation. Download aqiro-1.1.0-1.x86_64.rpm manually."
                .to_string();
    }
    let mut out_linux = ctx.run_ui(RawInput::default(), |ui| {
        let banner_cmds = render_update_notification_banner(ui, &palette, &win_state, false);
        assert!(banner_cmds.is_empty());
        let tab_cmds =
            render_updates_settings_tab(ui, &palette, &mut cfg.updates, &win_state, false);
        assert!(tab_cmds.is_empty());
    });
    assert!(!out_linux.shapes.is_empty());
    out_linux.textures_delta.clear();
    let _ = UpdateUiAction::CheckNow;
}

#[test]
fn renders_launcher_with_png_background_wallpaper_and_preloads_ocr() {
    let ctx = egui::Context::default();
    install_editorial_fonts(&ctx);
    let mut cfg = AppConfig::default();
    cfg.appearance.background_image_opacity = 0.35;
    let palette = ThemePalette::from_config(&cfg, &ctx);

    let bg_color = egui::ColorImage::filled([64, 36], egui::Color32::from_rgb(184, 71, 42));
    let bg_tex = ctx.load_texture("test_bg_wallpaper", bg_color, egui::TextureOptions::LINEAR);

    let mut query = String::new();
    let mut selected = 0usize;
    let mut show_actions = false;
    let mut request_focus = false;
    let mut preview_path = None;
    let mut preview_text = None;
    let mut preview_image = None;
    let app_icons = std::collections::HashMap::new();
    let update_state = UpdateUiState::default();
    let mut assets = BrandAssets::default();
    let ai_state = AiRuntimeUiState::default();
    let mut clip_filter = ClipboardFilter::All;
    let mut clip_sel = 0usize;
    let mut clip_thumbs = std::collections::HashMap::new();

    let mut out = ctx.run_ui(RawInput::default(), |ui| {
        let mut state = LauncherViewState {
            active_mode: SearchMode::Default,
            active_engine: WebSearchEngine::Google,
            web_search_cfg: &cfg.web_search,
            ai_provider: AiProviderKind::Groq,
            active_ai_model: None,
            ai_web_search: false,
            show_ai_citations: true,
            groq_key_configured: false,
            serpapi_key_configured: false,
            ai_state: &ai_state,
            next_mode_shortcut: "Alt+Right",
            prev_mode_shortcut: "Alt+Left",
            reduced_motion: true,
            pattern_cfg: &cfg.appearance.pattern,
            theme_default_pattern: PatternStyle::PaperGrain,
            query: &mut query,
            active_tab: CategoryFilter::All,
            results: &[],
            selected_index: &mut selected,
            show_actions_drawer: &mut show_actions,
            show_preview_pane: true,
            show_category_tabs: true,
            density: LayoutDensity::Expanded,
            row_height: 54.0,
            icon_size: 24.0,
            last_elapsed_ms: 0.4,
            is_indexing: false,
            is_watching: true,
            indexed_files_count: 10,
            discovered_apps_count: 5,
            hotkey_badge: "Alt+Space",
            status_banner: None,
            request_focus_input: &mut request_focus,
            intelli_search_enabled: false,
            intelli_shortcut: "Ctrl+I",
            intelli_stats: None,
            show_intelli_progress_details: false,
            intelli_progress_details: None,
            intelli_progress_tab: 0,
            intelli_progress_sort_by_extension: false,
            preview_cache_path: &mut preview_path,
            preview_cache_text: &mut preview_text,
            preview_cache_image: &mut preview_image,
            app_icons: &app_icons,
            brand_assets: &mut assets,
            clipboard: ClipboardUiState {
                entries: &[],
                filter: &mut clip_filter,
                selected_index: &mut clip_sel,
                ocr_busy_id: None,
                ocr_last_elapsed_ms: None,
                thumbnails: &mut clip_thumbs,
            },
            update_state: &update_state,
            background_image: Some(&bg_tex),
            background_image_opacity: cfg.appearance.background_image_opacity,
        };
        let cmds = render_launcher_view(ui, &palette, &mut state);
        assert!(cmds.is_empty());
    });
    assert!(!out.shapes.is_empty());
    out.textures_delta.clear();

    aqiro_ocr::OcrService::preload().expect("OCR model preloads cleanly");
    assert!(aqiro_ocr::OcrService::is_loaded());
    aqiro_ocr::OcrService::unload_now();
}
