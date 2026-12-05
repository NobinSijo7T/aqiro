use crate::ai_state::{AiRuntimeUiState, SecretUiState};
use crate::assets::BrandAssets;
use crate::fonts::{broad_sans_family, mono_family, mono_medium_family, serif_family};
use crate::theme::ThemePalette;
use crate::views::theme_studio::{
    ThemeStudioCommand, ThemeStudioUiState, ThemeStudioViewContext, render_appearance_studio,
};
use crate::views::updates::{UpdateUiAction, UpdateUiState, render_updates_settings_tab};
use aqiro_core::{
    AiProviderKind, AppConfig, IntelliStatsSnapshot, LayoutDensity, PerformanceProfile, SearchMode,
    WebSearchEngine, normalize_folder_input, suggested_intelli_folders,
};
use aqiro_indexer::IndexStats;
use aqiro_theme::ThemeRegistry;
use egui::{Align, Color32, CornerRadius, FontId, Key, Layout, Margin, RichText, Stroke, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Layout,
    Search,
    Performance,
    Ai,
    Behavior,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutTarget {
    Launcher,
    NextMode,
    PrevMode,
    Intelli,
}

pub enum SettingsCommand {
    Close,
    SaveConfig,
    ResetDefaults,
    RebuildIndex,
    ApplyHotkey(String),
    ApplyIntelliShortcut(String),
    ApplyModeShortcuts {
        next_mode: String,
        prev_mode: String,
    },
    RestoreDefaultShortcuts,
    InstallDesktopShortcut,
    SetStartupEnabled(bool),
    ReopenOnboarding,
    OpenLogsDir,
    OpenUrl(String),
    SaveGroqKey(String),
    DeleteGroqKey,
    TestGroqConnection,
    RefreshAiModels(AiProviderKind),
    TestOllamaConnection,
    SaveSerpApiKey(String),
    DeleteSerpApiKey,
    TestSerpApiConnection,
    ClearAiConversation,
    SwitchAiProvider(AiProviderKind),
    ThemeStudio(ThemeStudioCommand),
    IntelliStartOrScan,
    IntelliPause,
    IntelliResume,
    IntelliRebuild,
    IntelliClearIndex,
    IntelliLoadModels,
    IntelliUnloadModels,
    BrowseIntelliFolder,
    BrowseSearchFolder,
    BrowseExcludeFolder,
    UpdateAction(UpdateUiAction),
}

pub struct SettingsViewState<'a> {
    pub config: &'a mut AppConfig,
    pub tab: &'a mut SettingsTab,
    pub new_dir_input: &'a mut String,
    pub new_excl_input: &'a mut String,
    pub new_intelli_dir_input: &'a mut String,
    pub new_intelli_ext_input: &'a mut String,
    pub confirm_rebuild_intelli: &'a mut bool,
    pub index_stats: &'a IndexStats,
    pub intelli_stats: Option<&'a IntelliStatsSnapshot>,
    pub intelli_models_available: (bool, bool),
    pub apps_count: usize,
    pub hotkey_status: &'a str,
    pub mode_shortcut_status: Option<&'a (bool, String)>,
    pub capturing_shortcut: &'a mut Option<ShortcutTarget>,
    pub startup_status: Option<&'a str>,
    pub secrets_ui: &'a mut SecretUiState,
    pub ai_state: &'a AiRuntimeUiState,
    pub brand_assets: &'a mut BrandAssets,
    pub theme_registry: &'a ThemeRegistry,
    pub theme_studio: &'a mut ThemeStudioUiState,
    pub system_is_dark: bool,
    pub update_state: &'a UpdateUiState,
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut SettingsViewState<'_>,
) -> Vec<SettingsCommand> {
    let mut cmds = Vec::new();

    if let Some(target) = *state.capturing_shortcut
        && let Some(captured) = capture_shortcut_from_input(ui.ctx())
    {
        *state.capturing_shortcut = None;
        if let Some(spec) = captured {
            match target {
                ShortcutTarget::Launcher => {
                    cmds.push(SettingsCommand::ApplyHotkey(spec));
                }
                ShortcutTarget::NextMode => {
                    cmds.push(SettingsCommand::ApplyModeShortcuts {
                        next_mode: spec,
                        prev_mode: state.config.hotkeys.prev_mode.clone(),
                    });
                }
                ShortcutTarget::PrevMode => {
                    cmds.push(SettingsCommand::ApplyModeShortcuts {
                        next_mode: state.config.hotkeys.next_mode.clone(),
                        prev_mode: spec,
                    });
                }
                ShortcutTarget::Intelli => {
                    cmds.push(SettingsCommand::ApplyIntelliShortcut(spec));
                }
            }
        }
    }

    let tab = &mut *state.tab;

    // Header
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        ui.label(
            RichText::new("Settings")
                .font(FontId::new(30.0, serif_family()))
                .color(palette.ink),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            if render_capsule(ui, palette, "DONE", true).clicked() {
                cmds.push(SettingsCommand::SaveConfig);
                cmds.push(SettingsCommand::Close);
            }
        });
    });

    ui.add_space(12.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // Tab Switcher
    egui::ScrollArea::horizontal()
        .id_salt("settings_tabs")
        // This scroll area should only take the tab row's height. Keeping
        // vertical auto-shrink disabled lets it claim the remaining window
        // height on some native backends (notably Windows release builds),
        // leaving the settings body clipped below it.
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                egui::Frame::new()
                    .fill(palette.capsule_alt_bg)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(palette.capsule_radius)
                    .inner_margin(Margin::symmetric(3, 3))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (t, label) in [
                            (SettingsTab::Appearance, "APPEARANCE"),
                            (SettingsTab::Layout, "LAYOUT"),
                            (SettingsTab::Search, "SEARCH"),
                            (SettingsTab::Performance, "PERFORMANCE"),
                            (SettingsTab::Ai, "AI & WEB"),
                            (SettingsTab::Behavior, "SHORTCUTS & BEHAVIOR"),
                            (SettingsTab::Updates, "UPDATES"),
                        ] {
                            let active = *tab == t;
                            let fill = if active {
                                palette.capsule_bg
                            } else {
                                Color32::TRANSPARENT
                            };
                            let text_col = if active {
                                palette.capsule_ink
                            } else {
                                palette.capsule_alt_ink
                            };
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(text_col),
                            )
                            .fill(fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(palette.capsule_radius)
                            .min_size(Vec2::new(76.0, 26.0));
                            if ui.add(btn).clicked() {
                                *tab = t;
                            }
                        }
                    });
                ui.add_space(24.0);
            });
        });

    ui.add_space(10.0);
    draw_hairline(ui, palette.rule);

    let footer_h = 48.0;
    let scroll_h = (ui.available_height() - footer_h).max(180.0);
    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .max_height(scroll_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 24.0).max(280.0));
                    match *state.tab {
                        SettingsTab::Appearance => {
                            let mut studio_ctx = ThemeStudioViewContext {
                                config: state.config,
                                registry: state.theme_registry,
                                studio: state.theme_studio,
                                system_is_dark: state.system_is_dark,
                                active_tokens: &palette.tokens,
                            };
                            for sc in render_appearance_studio(ui, palette, &mut studio_ctx) {
                                cmds.push(SettingsCommand::ThemeStudio(sc));
                            }
                        }
                        SettingsTab::Layout => render_layout_tab(ui, palette, state.config),
                        SettingsTab::Search => render_search_tab(
                            ui,
                            palette,
                            state.config,
                            state.new_dir_input,
                            state.new_excl_input,
                            state.new_intelli_dir_input,
                            state.new_intelli_ext_input,
                            state.confirm_rebuild_intelli,
                            state.index_stats,
                            state.intelli_stats,
                            state.apps_count,
                            state.brand_assets,
                            &mut cmds,
                        ),
                        SettingsTab::Performance => render_performance_tab(
                            ui,
                            palette,
                            state.config,
                            state.intelli_stats,
                            state.intelli_models_available,
                            &mut cmds,
                        ),
                        SettingsTab::Ai => render_ai_tab(
                            ui,
                            palette,
                            state.config,
                            state.secrets_ui,
                            state.ai_state,
                            &mut cmds,
                        ),
                        SettingsTab::Behavior => render_behavior_tab(
                            ui,
                            palette,
                            state.config,
                            state.hotkey_status,
                            state.mode_shortcut_status,
                            state.capturing_shortcut,
                            state.startup_status,
                            &mut cmds,
                        ),
                        SettingsTab::Updates => {
                            for act in render_updates_settings_tab(
                                ui,
                                palette,
                                &mut state.config.updates,
                                state.update_state,
                                cfg!(windows),
                            ) {
                                cmds.push(SettingsCommand::UpdateAction(act));
                            }
                        }
                    }
                });
            });
            ui.add_space(16.0);
        });

    // Charcoal closing band
    egui::Frame::new()
        .fill(palette.closing_bg)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(24, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let reset_btn = egui::Button::new(
                    RichText::new("RESET DEFAULTS")
                        .font(FontId::new(11.0, mono_medium_family()))
                        .color(palette.closing_bg),
                )
                .fill(palette.closing_ink)
                .stroke(Stroke::NONE)
                .corner_radius(palette.capsule_radius)
                .min_size(Vec2::new(124.0, 28.0));
                if ui.add(reset_btn).clicked() {
                    cmds.push(SettingsCommand::ResetDefaults);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("ESC TO RETURN TO SEARCH")
                            .font(FontId::new(10.5, mono_family()))
                            .color(palette.closing_muted),
                    );
                });
            });
        });

    cmds
}

fn render_layout_tab(ui: &mut egui::Ui, palette: &ThemePalette, config: &mut AppConfig) {
    section_title(ui, palette, "Window & Editorial Grid");
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Density");
        ui.add_space(12.0);
        ui.selectable_value(
            &mut config.layout.density,
            LayoutDensity::Expanded,
            "Expanded",
        );
        ui.selectable_value(
            &mut config.layout.density,
            LayoutDensity::Compact,
            "Compact",
        );
    });
    ui.add_space(10.0);
    editorial_slider(
        ui,
        palette,
        "Window Width",
        &mut config.layout.window_width,
        640.0..=1120.0,
        "px",
    );
    editorial_slider(
        ui,
        palette,
        "Window Height",
        &mut config.layout.window_height,
        400.0..=760.0,
        "px",
    );
    editorial_slider(
        ui,
        palette,
        "Result Row Height",
        &mut config.layout.row_height,
        38.0..=68.0,
        "px",
    );
    ui.add_space(6.0);
    ui.checkbox(
        &mut config.layout.show_preview_pane,
        "Show Preview & Action Inspector",
    );
    ui.checkbox(
        &mut config.layout.show_category_tabs,
        "Show View Toggle Tabs",
    );
}

#[allow(clippy::too_many_arguments)]
fn render_search_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    new_dir_input: &mut String,
    new_excl_input: &mut String,
    new_intelli_dir_input: &mut String,
    new_intelli_ext_input: &mut String,
    confirm_rebuild_intelli: &mut bool,
    index_stats: &IndexStats,
    intelli_stats: Option<&IntelliStatsSnapshot>,
    apps_count: usize,
    brand_assets: &mut BrandAssets,
    cmds: &mut Vec<SettingsCommand>,
) {
    let ctx = ui.ctx().clone();

    section_title(ui, palette, "Search Modes & Web Search");
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Default Search Mode");
        ui.add_space(10.0);
        for mode in SearchMode::ALL {
            ui.selectable_value(&mut config.default_search_mode, mode, mode.label());
        }
    });
    ui.add_space(10.0);

    ui.label(
        RichText::new("DEFAULT SEARCH ENGINE")
            .font(FontId::new(10.5, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for engine in WebSearchEngine::ALL {
            let selected = config.web_search.default_engine == engine;
            let tex = brand_assets.search_engine_texture(&ctx, engine).cloned();
            let stroke = if selected {
                Stroke::new(1.5, palette.terracotta)
            } else {
                palette.hairline_stroke()
            };
            let fill = if selected {
                palette.parchment
            } else {
                palette.capsule_alt_bg
            };
            let resp = egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(t) = tex {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                            ui.painter().image(
                                t.id(),
                                r,
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.add_space(6.0);
                        }
                        ui.label(
                            RichText::new(engine.display_name())
                                .font(FontId::new(12.0, mono_medium_family()))
                                .color(palette.ink),
                        );
                    });
                })
                .response
                .interact(egui::Sense::click());
            if resp.clicked() {
                config.web_search.default_engine = engine;
                if !config.web_search.enabled_engines.contains(&engine) {
                    config.web_search.enabled_engines.push(engine);
                }
            }
            ui.add_space(6.0);
        }
    });

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        mono_label(ui, palette, "Enabled Engines");
        ui.add_space(8.0);
        for engine in WebSearchEngine::ALL {
            let mut enabled = config.web_search.enabled_engines.contains(&engine);
            if ui.checkbox(&mut enabled, engine.display_name()).changed() {
                if enabled {
                    if !config.web_search.enabled_engines.contains(&engine) {
                        config.web_search.enabled_engines.push(engine);
                    }
                } else if config.web_search.enabled_engines.len() > 1 {
                    config.web_search.enabled_engines.retain(|e| *e != engine);
                    if config.web_search.default_engine == engine
                        && let Some(&first) = config.web_search.enabled_engines.first()
                    {
                        config.web_search.default_engine = first;
                    }
                }
            }
        }
    });

    ui.add_space(8.0);
    ui.label(
        RichText::new(format!(
            "Mode shortcuts: {} (Previous)  ·  {} (Next) — customize in Shortcuts & Behavior.",
            config.hotkeys.prev_mode, config.hotkeys.next_mode
        ))
        .font(FontId::new(11.0, mono_family()))
        .color(palette.ink_muted),
    );

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(12.0);

    section_title(ui, palette, "Local Providers & Tantivy Index");
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Status: {}  |  Watcher: {} ({} updates)  |  Apps: {}  |  Files: {}  |  Tantivy Docs: {}",
                if index_stats.is_indexing {
                    "Indexing"
                } else {
                    "Ready"
                },
                if index_stats.is_watching { "Live" } else { "Off" },
                index_stats.incremental_updates,
                apps_count,
                index_stats.total_entries,
                index_stats.tantivy_docs,
            ))
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
        );
    });
    ui.add_space(8.0);
    if render_capsule(ui, palette, "REBUILD INDEX", true).clicked() {
        cmds.push(SettingsCommand::RebuildIndex);
    }

    ui.add_space(12.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    ui.checkbox(
        &mut config.search.enable_app_provider,
        "Enable Application Search",
    );
    editorial_slider(
        ui,
        palette,
        "App Search Priority",
        &mut config.search.app_priority,
        0..=200,
        "",
    );
    ui.checkbox(
        &mut config.search.enable_file_provider,
        "Enable File & Folder Search",
    );
    editorial_slider(
        ui,
        palette,
        "File Search Priority",
        &mut config.search.file_priority,
        0..=200,
        "",
    );
    editorial_slider(
        ui,
        palette,
        "Max Directory Depth",
        &mut config.search.max_index_depth,
        1..=12,
        "lv",
    );

    ui.add_space(12.0);
    ui.label(
        RichText::new("INDEXED DIRECTORIES")
            .font(FontId::new(11.0, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(4.0);
    let mut remove_dir_idx = None;
    for (idx, dir) in config.search.indexed_directories.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(dir.display().to_string())
                    .font(FontId::new(12.0, mono_family()))
                    .color(palette.ink),
            );
            if render_capsule(ui, palette, "REMOVE", false).clicked() {
                remove_dir_idx = Some(idx);
            }
        });
    }
    if let Some(idx) = remove_dir_idx {
        config.search.indexed_directories.remove(idx);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let dir_resp = underlined_input(ui, palette, new_dir_input, "Add folder path...", 300.0);
        let enter_dir = dir_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        let browse_clicked = render_capsule(ui, palette, "ADD PATH", true).clicked();
        if enter_dir {
            let trimmed = new_dir_input.trim().trim_matches(|c| c == '"' || c == '\'');
            if !trimmed.is_empty() {
                let p = if let Some(rest) = trimmed
                    .strip_prefix("~/")
                    .or_else(|| trimmed.strip_prefix("~\\"))
                    && let Some(home) =
                        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
                {
                    PathBuf::from(home).join(rest)
                } else {
                    PathBuf::from(trimmed)
                };
                if !config.search.indexed_directories.contains(&p) {
                    config.search.indexed_directories.push(p);
                }
                new_dir_input.clear();
            }
        } else if browse_clicked {
            cmds.push(SettingsCommand::BrowseSearchFolder);
        }
    });

    ui.add_space(14.0);
    ui.label(
        RichText::new("EXCLUDED FOLDER NAMES & LOCATIONS")
            .font(FontId::new(11.0, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let mut remove_excl = None;
        for (idx, name) in config.search.excluded_directories.iter().enumerate() {
            if render_capsule(ui, palette, &format!("{name} x"), false).clicked() {
                remove_excl = Some(idx);
            }
        }
        if let Some(idx) = remove_excl {
            config.search.excluded_directories.remove(idx);
        }
    });
    let mut remove_excluded_path = None;
    for (idx, path) in config.search.excluded_paths.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(path.display().to_string())
                        .font(FontId::new(11.0, mono_family()))
                        .color(palette.ink),
                )
                .wrap(),
            );
            if render_capsule(ui, palette, "REMOVE", false).clicked() {
                remove_excluded_path = Some(idx);
            }
        });
    }
    if let Some(idx) = remove_excluded_path {
        config.search.excluded_paths.remove(idx);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let excl_resp = underlined_input(
            ui,
            palette,
            new_excl_input,
            "Exclude folder name (e.g. dist)",
            240.0,
        );
        let enter_excl = excl_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        if enter_excl {
            let trimmed = new_excl_input.trim().to_string();
            if !trimmed.is_empty() && !config.search.excluded_directories.contains(&trimmed) {
                config.search.excluded_directories.push(trimmed);
                new_excl_input.clear();
            }
        } else if render_capsule(ui, palette, "EXCLUDE", false).clicked() {
            cmds.push(SettingsCommand::BrowseExcludeFolder);
        }
    });

    ui.add_space(16.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(12.0);
    render_intelli_indexing_section(
        ui,
        palette,
        config,
        new_intelli_dir_input,
        new_intelli_ext_input,
        confirm_rebuild_intelli,
        intelli_stats,
        cmds,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_intelli_indexing_section(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    new_intelli_dir_input: &mut String,
    new_intelli_ext_input: &mut String,
    confirm_rebuild_intelli: &mut bool,
    intelli_stats: Option<&IntelliStatsSnapshot>,
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "Intelli Search & Content Indexing");
    ui.label(
        RichText::new(
            "Understand your files locally with PP-OCRv5 and All-MiniLM-L6-v2 without slowing normal search.",
        )
        .font(FontId::new(11.5, mono_family()))
        .color(palette.ink_muted),
    );
    ui.add_space(8.0);

    ui.checkbox(
        &mut config.intelli.enabled,
        "Enable Intelli Search by default in launcher",
    );
    ui.checkbox(
        &mut config.intelli.background_indexing_enabled,
        "Background Content Indexing (ahead of time)",
    );

    ui.add_space(10.0);
    ui.label(
        RichText::new("INTELLI SEARCH FOLDERS (OCR & SEMANTIC)")
            .font(FontId::new(11.0, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.label(
        RichText::new(
            "Only files inside these folders are extracted for OCR, PDF text, and semantic embeddings. Keep this list focused for ~100–150 MB RAM.",
        )
        .font(FontId::new(10.5, mono_family()))
        .color(palette.ink_muted),
    );
    ui.add_space(4.0);
    if config.intelli.indexed_directories.is_empty() {
        ui.label(
            RichText::new("No folders selected yet — background OCR & semantic models stay unloaded (minimal RAM).")
                .font(FontId::new(11.0, mono_family()))
                .color(palette.accent_ink),
        );
    }
    let mut rm_intelli_dir = None;
    for (idx, dir) in config.intelli.indexed_directories.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(dir.display().to_string())
                    .font(FontId::new(12.0, mono_family()))
                    .color(palette.ink),
            );
            if render_capsule(ui, palette, "REMOVE", false).clicked() {
                rm_intelli_dir = Some(idx);
            }
        });
    }
    if let Some(idx) = rm_intelli_dir {
        config.intelli.indexed_directories.remove(idx);
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (label, path) in suggested_intelli_folders() {
            if !config.intelli.indexed_directories.contains(&path)
                && render_capsule(
                    ui,
                    palette,
                    &format!("+ {}", label.to_ascii_uppercase()),
                    false,
                )
                .clicked()
            {
                config.intelli.indexed_directories.push(path);
            }
        }
        if render_capsule(ui, palette, "BROWSE FOLDER", false).clicked() {
            cmds.push(SettingsCommand::BrowseIntelliFolder);
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let dir_resp = underlined_input(
            ui,
            palette,
            new_intelli_dir_input,
            "Add Intelli folder path (e.g. ~/Documents/Notes)...",
            300.0,
        );
        let enter_dir = dir_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        let browse_clicked = render_capsule(ui, palette, "ADD INTELLI PATH", true).clicked();
        if enter_dir {
            if let Some(p) = normalize_folder_input(new_intelli_dir_input) {
                if !config.intelli.indexed_directories.contains(&p) {
                    config.intelli.indexed_directories.push(p);
                }
                new_intelli_dir_input.clear();
            }
        } else if browse_clicked {
            cmds.push(SettingsCommand::BrowseIntelliFolder);
        }
    });

    ui.add_space(10.0);
    if let Some(stats) = intelli_stats {
        ui.label(
            RichText::new(format!(
                "Stage: {}  |  Indexed Docs: {}  |  Images: {}  |  PDFs: {}  |  Text: {}  |  Queued: {}  |  Chunks: {}  |  OCR Runs: {}  |  Failed: {}",
                stats.stage.label(),
                stats.total_indexed_documents,
                stats.images_processed,
                stats.pdfs_processed,
                stats.text_files_processed,
                stats.queued_jobs,
                stats.semantic_chunks_created,
                stats.ocr_jobs_completed,
                stats.failures.len(),
            ))
            .font(FontId::new(11.0, mono_family()))
            .color(palette.ink_muted),
        );
        if !stats.status_detail.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Status: {}{}",
                    stats.status_detail,
                    if stats.on_battery {
                        " (on battery)"
                    } else {
                        ""
                    }
                ))
                .font(FontId::new(10.5, mono_family()))
                .color(palette.accent_ink),
            );
        }
    }

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if render_capsule(ui, palette, "START SCAN", true).clicked() {
            cmds.push(SettingsCommand::IntelliStartOrScan);
        }
        let is_paused = intelli_stats.is_some_and(|s| s.is_paused);
        if render_capsule(
            ui,
            palette,
            if is_paused { "RESUME" } else { "PAUSE" },
            false,
        )
        .clicked()
        {
            cmds.push(if is_paused {
                SettingsCommand::IntelliResume
            } else {
                SettingsCommand::IntelliPause
            });
        }
        if !*confirm_rebuild_intelli {
            if render_capsule(ui, palette, "REBUILD INTELLI INDEX", false).clicked() {
                *confirm_rebuild_intelli = true;
            }
        } else {
            if render_capsule(ui, palette, "CONFIRM REBUILD", true).clicked() {
                *confirm_rebuild_intelli = false;
                cmds.push(SettingsCommand::IntelliRebuild);
            }
            if render_capsule(ui, palette, "CANCEL", false).clicked() {
                *confirm_rebuild_intelli = false;
            }
        }
        if render_capsule(ui, palette, "CLEAR INTELLI INDEX", false).clicked() {
            *confirm_rebuild_intelli = false;
            cmds.push(SettingsCommand::IntelliClearIndex);
        }
    });

    ui.add_space(10.0);
    editorial_slider(
        ui,
        palette,
        "Max File Size (OCR & Docs)",
        &mut config.intelli.max_file_size_mb,
        1..=250,
        "MB",
    );
    editorial_slider(
        ui,
        palette,
        "Max PDF Pages Per File",
        &mut config.intelli.max_pdf_pages,
        1..=500,
        "pg",
    );
    editorial_slider(
        ui,
        palette,
        "Max Queued Jobs",
        &mut config.intelli.max_queued_jobs,
        32..=2048,
        "",
    );

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "OCR Language");
        ui.add_space(10.0);
        if render_capsule(
            ui,
            palette,
            "ENGLISH (PP-OCRv5)",
            config.intelli.ocr_language == "en",
        )
        .clicked()
        {
            config.intelli.ocr_language = "en".to_string();
        }
    });

    ui.add_space(10.0);
    ui.label(
        RichText::new("EXCLUDED FILE EXTENSIONS")
            .font(FontId::new(11.0, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let mut remove_ext = None;
        for (idx, ext) in config.intelli.excluded_extensions.iter().enumerate() {
            if render_capsule(ui, palette, &format!(".{ext} x"), false).clicked() {
                remove_ext = Some(idx);
            }
        }
        if let Some(idx) = remove_ext {
            config.intelli.excluded_extensions.remove(idx);
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let ext_resp = underlined_input(
            ui,
            palette,
            new_intelli_ext_input,
            "Exclude extension (e.g. bin)",
            220.0,
        );
        let enter_ext = ext_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        if enter_ext || render_capsule(ui, palette, "EXCLUDE EXT", false).clicked() {
            let trimmed = new_intelli_ext_input
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if !trimmed.is_empty() && !config.intelli.excluded_extensions.contains(&trimmed) {
                config.intelli.excluded_extensions.push(trimmed);
                new_intelli_ext_input.clear();
            }
        }
    });

    if let Some(stats) = intelli_stats
        && !stats.failures.is_empty()
    {
        ui.add_space(12.0);
        ui.label(
            RichText::new("RECENT INDEXING FAILURES")
                .font(FontId::new(11.0, broad_sans_family()))
                .color(palette.danger),
        );
        ui.add_space(4.0);
        for failure in stats.failures.iter().take(5) {
            ui.label(
                RichText::new(format!("{} — {}", failure.path, failure.reason))
                    .font(FontId::new(10.5, mono_family()))
                    .color(palette.ink_muted),
            );
        }
    }
}

fn render_performance_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    intelli_stats: Option<&IntelliStatsSnapshot>,
    intelli_models_available: (bool, bool),
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "Indexing Resource Profile");
    ui.label(
        RichText::new(config.intelli.performance_profile.summary())
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(8.0);

    ui.horizontal_wrapped(|ui| {
        for profile in PerformanceProfile::ALL {
            if render_capsule(
                ui,
                palette,
                profile.label(),
                config.intelli.performance_profile == profile,
            )
            .clicked()
            {
                config.intelli.apply_profile(profile);
            }
            ui.add_space(4.0);
        }
    });

    ui.add_space(10.0);
    ui.checkbox(
        &mut config.intelli.pause_on_battery,
        "Automatically pause heavy OCR & embedding when running on battery",
    );
    ui.checkbox(
        &mut config.intelli.prefer_idle_periods,
        "Prefer user-idle periods for heavy OCR & embedding batches",
    );

    ui.add_space(8.0);
    editorial_slider(
        ui,
        palette,
        "OCR Worker Threads",
        &mut config.intelli.max_ocr_workers,
        1..=2,
        "",
    );
    editorial_slider(
        ui,
        palette,
        "Semantic Worker Threads",
        &mut config.intelli.max_semantic_workers,
        1..=2,
        "",
    );
    editorial_slider(
        ui,
        palette,
        "Max OCR Image Dimension",
        &mut config.intelli.max_image_dimension,
        640..=4096,
        "px",
    );
    editorial_slider(
        ui,
        palette,
        "Model Idle Unload Timeout",
        &mut config.intelli.model_idle_unload_secs,
        15..=600,
        "s",
    );

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);
    section_title(ui, palette, "Local Model Memory");
    let (ocr_avail, sem_avail) = intelli_models_available;
    if let Some(stats) = intelli_stats {
        ui.label(
            RichText::new(format!(
                "PP-OCRv5: {} ({})  |  All-MiniLM-L6-v2: {} ({})",
                if ocr_avail { "Ready" } else { "Missing" },
                if stats.ocr_model_loaded {
                    "Loaded in RAM"
                } else {
                    "Unloaded"
                },
                if sem_avail { "Ready" } else { "Missing" },
                if stats.semantic_model_loaded {
                    "Loaded in RAM"
                } else {
                    "Unloaded"
                },
            ))
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink),
        );
    } else {
        ui.label(
            RichText::new(format!(
                "PP-OCRv5: {}  |  All-MiniLM-L6-v2: {}  (Worker inactive)",
                if ocr_avail { "Ready" } else { "Missing" },
                if sem_avail { "Ready" } else { "Missing" },
            ))
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if render_capsule(ui, palette, "LOAD MODELS NOW", true).clicked() {
            cmds.push(SettingsCommand::IntelliLoadModels);
        }
        ui.add_space(8.0);
        if render_capsule(ui, palette, "UNLOAD MODELS NOW", false).clicked() {
            cmds.push(SettingsCommand::IntelliUnloadModels);
        }
    });
}

fn render_ai_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    secrets_ui: &mut SecretUiState,
    ai_state: &AiRuntimeUiState,
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "AI Provider");
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Active Provider");
        ui.add_space(10.0);
        for kind in AiProviderKind::ALL {
            if render_capsule(ui, palette, kind.display_name(), config.ai.provider == kind)
                .clicked()
                && config.ai.provider != kind
            {
                cmds.push(SettingsCommand::SwitchAiProvider(kind));
            }
            ui.add_space(4.0);
        }
    });

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // Groq Configuration
    section_title(ui, palette, "Groq Cloud");
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Stored Key: {}",
                if secrets_ui.groq_key_present {
                    &secrets_ui.groq_key_preview
                } else {
                    "Not configured"
                }
            ))
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
        );
        ui.add_space(10.0);
        if render_capsule(ui, palette, "GET STARTED WITH GROQ", false).clicked() {
            cmds.push(SettingsCommand::OpenUrl("https://groq.com/".to_string()));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let edit = egui::TextEdit::singleline(&mut secrets_ui.groq_key_input)
            .password(!secrets_ui.groq_key_visible)
            .hint_text("gsk_...")
            .font(FontId::new(12.0, mono_family()))
            .desired_width(250.0);
        ui.add(edit);
        if render_capsule(
            ui,
            palette,
            if secrets_ui.groq_key_visible {
                "HIDE"
            } else {
                "SHOW"
            },
            false,
        )
        .clicked()
        {
            secrets_ui.groq_key_visible = !secrets_ui.groq_key_visible;
        }
        if render_capsule(ui, palette, "SAVE KEY", true).clicked() {
            cmds.push(SettingsCommand::SaveGroqKey(
                secrets_ui.groq_key_input.clone(),
            ));
        }
        if secrets_ui.groq_key_present && render_capsule(ui, palette, "DELETE", false).clicked() {
            cmds.push(SettingsCommand::DeleteGroqKey);
        }
        if render_capsule(
            ui,
            palette,
            if secrets_ui.groq_testing {
                "TESTING..."
            } else {
                "TEST CONNECTION"
            },
            false,
        )
        .clicked()
            && !secrets_ui.groq_testing
        {
            cmds.push(SettingsCommand::TestGroqConnection);
        }
    });
    if let Some((ok, msg)) = &secrets_ui.groq_status {
        ui.add_space(4.0);
        ui.label(
            RichText::new(msg)
                .font(FontId::new(11.5, mono_medium_family()))
                .color(if *ok {
                    palette.terracotta
                } else {
                    palette.danger
                }),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Preferred Groq Model");
        ui.add_space(8.0);
        let cur = config
            .ai
            .groq
            .preferred_model
            .as_deref()
            .unwrap_or("None selected");
        egui::ComboBox::from_id_salt("settings_groq_model")
            .selected_text(RichText::new(cur).font(FontId::new(11.5, mono_family())))
            .width(240.0)
            .show_ui(ui, |ui| {
                for m in &ai_state.groq_models {
                    let sel = config.ai.groq.preferred_model.as_deref() == Some(m.id.as_str());
                    if ui.selectable_label(sel, &m.display_name).clicked() {
                        config.ai.groq.preferred_model = Some(m.id.clone());
                    }
                }
            });
        if render_capsule(ui, palette, "REFRESH MODELS", false).clicked() {
            cmds.push(SettingsCommand::RefreshAiModels(AiProviderKind::Groq));
        }
    });

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // Ollama Configuration
    section_title(ui, palette, "Ollama Local");
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Server URL");
        ui.add_space(8.0);
        underlined_input(
            ui,
            palette,
            &mut config.ai.ollama.server_url,
            "http://localhost:11434",
            240.0,
        );
        ui.add_space(8.0);
        if render_capsule(
            ui,
            palette,
            if secrets_ui.ollama_testing {
                "TESTING..."
            } else {
                "TEST CONNECTION"
            },
            true,
        )
        .clicked()
            && !secrets_ui.ollama_testing
        {
            cmds.push(SettingsCommand::TestOllamaConnection);
        }
        if render_capsule(ui, palette, "GET OLLAMA", false).clicked() {
            cmds.push(SettingsCommand::OpenUrl("https://ollama.com/".to_string()));
        }
    });
    if let Some((ok, msg)) = &secrets_ui.ollama_status {
        ui.add_space(4.0);
        ui.label(
            RichText::new(msg)
                .font(FontId::new(11.5, mono_medium_family()))
                .color(if *ok {
                    palette.terracotta
                } else {
                    palette.danger
                }),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Preferred Ollama Model");
        ui.add_space(8.0);
        let cur = config
            .ai
            .ollama
            .preferred_model
            .as_deref()
            .unwrap_or("None selected");
        egui::ComboBox::from_id_salt("settings_ollama_model")
            .selected_text(RichText::new(cur).font(FontId::new(11.5, mono_family())))
            .width(240.0)
            .show_ui(ui, |ui| {
                for m in &ai_state.ollama_models {
                    let sel = config.ai.ollama.preferred_model.as_deref() == Some(m.id.as_str());
                    if ui.selectable_label(sel, &m.display_name).clicked() {
                        config.ai.ollama.preferred_model = Some(m.id.clone());
                    }
                }
            });
        if render_capsule(ui, palette, "REFRESH MODELS", false).clicked() {
            cmds.push(SettingsCommand::RefreshAiModels(AiProviderKind::Ollama));
        }
    });

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // Web Grounding (SerpAPI)
    section_title(ui, palette, "Web Search (SerpAPI)");
    ui.checkbox(
        &mut config.ai.web_grounding.enabled_by_default,
        "Enable AI \"Search the web\" by default when opening AI Mode",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Stored SerpAPI Key: {}",
                if secrets_ui.serpapi_key_present {
                    &secrets_ui.serpapi_key_preview
                } else {
                    "Not configured"
                }
            ))
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
        );
        ui.add_space(10.0);
        if render_capsule(ui, palette, "GET A SERPAPI KEY", false).clicked() {
            cmds.push(SettingsCommand::OpenUrl("https://serpapi.com/".to_string()));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let edit = egui::TextEdit::singleline(&mut secrets_ui.serpapi_key_input)
            .password(!secrets_ui.serpapi_key_visible)
            .hint_text("SerpAPI key...")
            .font(FontId::new(12.0, mono_family()))
            .desired_width(250.0);
        ui.add(edit);
        if render_capsule(
            ui,
            palette,
            if secrets_ui.serpapi_key_visible {
                "HIDE"
            } else {
                "SHOW"
            },
            false,
        )
        .clicked()
        {
            secrets_ui.serpapi_key_visible = !secrets_ui.serpapi_key_visible;
        }
        if render_capsule(ui, palette, "SAVE KEY", true).clicked() {
            cmds.push(SettingsCommand::SaveSerpApiKey(
                secrets_ui.serpapi_key_input.clone(),
            ));
        }
        if secrets_ui.serpapi_key_present && render_capsule(ui, palette, "DELETE", false).clicked()
        {
            cmds.push(SettingsCommand::DeleteSerpApiKey);
        }
        if render_capsule(
            ui,
            palette,
            if secrets_ui.serpapi_testing {
                "TESTING..."
            } else {
                "TEST CONNECTION"
            },
            false,
        )
        .clicked()
            && !secrets_ui.serpapi_testing
        {
            cmds.push(SettingsCommand::TestSerpApiConnection);
        }
    });
    if let Some((ok, msg)) = &secrets_ui.serpapi_status {
        ui.add_space(4.0);
        ui.label(
            RichText::new(msg)
                .font(FontId::new(11.5, mono_medium_family()))
                .color(if *ok {
                    palette.terracotta
                } else {
                    palette.danger
                }),
        );
    }
    ui.add_space(6.0);
    editorial_slider(
        ui,
        palette,
        "Web Results Limit",
        &mut config.ai.web_grounding.max_results,
        1..=10,
        "",
    );
    editorial_slider(
        ui,
        palette,
        "Web Context Limit",
        &mut config.ai.web_grounding.context_char_limit,
        1500..=12000,
        "ch",
    );
    ui.checkbox(
        &mut config.ai.web_grounding.show_citations,
        "Show Source Citations Under AI Answers",
    );

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // AI Behavior
    section_title(ui, palette, "AI Behavior");
    ui.checkbox(
        &mut config.ai.streaming,
        "Stream AI Responses Token-by-Token",
    );
    editorial_slider(
        ui,
        palette,
        "Max Response Tokens",
        &mut config.ai.max_tokens,
        128..=4096,
        "tok",
    );
    editorial_slider(
        ui,
        palette,
        "Request Timeout",
        &mut config.ai.timeout_secs,
        10..=180,
        "s",
    );
    ui.add_space(6.0);
    if render_capsule(ui, palette, "CLEAR CONVERSATION", false).clicked() {
        cmds.push(SettingsCommand::ClearAiConversation);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_behavior_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    hotkey_status: &str,
    mode_shortcut_status: Option<&(bool, String)>,
    capturing_shortcut: &mut Option<ShortcutTarget>,
    startup_status: Option<&str>,
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "Keyboard Shortcuts");
    for (label, target, current_spec) in [
        (
            "Global Hotkey",
            ShortcutTarget::Launcher,
            config.hotkeys.toggle_launcher.as_str(),
        ),
        (
            "Next Search Mode",
            ShortcutTarget::NextMode,
            config.hotkeys.next_mode.as_str(),
        ),
        (
            "Previous Search Mode",
            ShortcutTarget::PrevMode,
            config.hotkeys.prev_mode.as_str(),
        ),
        (
            "Toggle Intelli Search",
            ShortcutTarget::Intelli,
            config.hotkeys.toggle_intelli.as_str(),
        ),
    ] {
        let capturing = *capturing_shortcut == Some(target);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(172.0, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    mono_label(ui, palette, label);
                },
            );
            egui::Frame::new()
                .fill(palette.capsule_alt_bg)
                .stroke(if capturing {
                    Stroke::new(1.5, palette.terracotta)
                } else {
                    palette.hairline_stroke()
                })
                .corner_radius(palette.capsule_radius)
                .inner_margin(Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    let display = if capturing {
                        "Press shortcut keys (Esc to cancel)...".to_string()
                    } else {
                        current_spec.to_string()
                    };
                    ui.label(
                        RichText::new(display)
                            .font(FontId::new(11.5, mono_medium_family()))
                            .color(if capturing {
                                palette.terracotta
                            } else {
                                palette.ink
                            }),
                    );
                });
            ui.add_space(8.0);
            if render_capsule(
                ui,
                palette,
                if capturing { "CANCEL" } else { "SET SHORTCUT" },
                capturing,
            )
            .clicked()
            {
                *capturing_shortcut = if capturing { None } else { Some(target) };
            }
            if target == ShortcutTarget::Launcher {
                #[cfg(target_os = "linux")]
                {
                    ui.add_space(6.0);
                    if render_capsule(ui, palette, "INSTALL GNOME SHORTCUT", false).clicked() {
                        cmds.push(SettingsCommand::InstallDesktopShortcut);
                    }
                }
            } else if target == ShortcutTarget::PrevMode {
                ui.add_space(6.0);
                if render_capsule(ui, palette, "RESTORE DEFAULTS", false).clicked() {
                    *capturing_shortcut = None;
                    cmds.push(SettingsCommand::RestoreDefaultShortcuts);
                }
            }
        });
        if target == ShortcutTarget::Launcher {
            ui.add_space(4.0);
            ui.label(
                RichText::new(hotkey_status)
                    .font(FontId::new(11.5, mono_family()))
                    .color(palette.ink_muted),
            );
        }
        ui.add_space(8.0);
    }

    if let Some((ok, msg)) = mode_shortcut_status {
        ui.add_space(4.0);
        ui.label(
            RichText::new(msg)
                .font(FontId::new(11.5, mono_medium_family()))
                .color(if *ok {
                    palette.terracotta
                } else {
                    palette.danger
                }),
        );
    }

    ui.add_space(14.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    section_title(ui, palette, "Behavior & Startup");
    if ui
        .checkbox(&mut config.behavior.start_on_login, "Start AQIRO at Login")
        .changed()
    {
        cmds.push(SettingsCommand::SetStartupEnabled(
            config.behavior.start_on_login,
        ));
    }
    if let Some(status) = startup_status {
        ui.label(
            RichText::new(status)
                .font(FontId::new(11.0, mono_family()))
                .color(palette.ink_muted),
        );
    }
    ui.add_space(10.0);
    editorial_slider(
        ui,
        palette,
        "Max Search Results",
        &mut config.behavior.max_results,
        10..=500,
        "",
    );
    editorial_slider(
        ui,
        palette,
        "Search Delay",
        &mut config.behavior.search_debounce_ms,
        0..=250,
        "ms",
    );
    ui.add_space(4.0);
    ui.checkbox(&mut config.behavior.hide_on_escape, "Hide Window on Escape");
    ui.checkbox(
        &mut config.behavior.hide_on_launch,
        "Hide Window After Launching Result",
    );
    ui.checkbox(
        &mut config.behavior.track_usage_history,
        "Track Usage Frequency for Smarter Ranking",
    );
    ui.add_space(10.0);
    section_title(ui, palette, "Clipboard History & OCR");
    ui.checkbox(
        &mut config.clipboard.enabled,
        "Enable Clipboard History Monitor",
    );
    ui.checkbox(
        &mut config.clipboard.capture_images,
        "Capture Screenshots & Images",
    );
    ui.checkbox(
        &mut config.clipboard.auto_paste_on_select,
        "Auto-Paste Clicked Item Into Active Input Box",
    );
    editorial_slider(
        ui,
        palette,
        "Max Clipboard Items",
        &mut config.clipboard.max_history_items,
        20..=300,
        "",
    );
    ui.add_space(12.0);
    if render_capsule(ui, palette, "RE-OPEN ONBOARDING", false).clicked() {
        cmds.push(SettingsCommand::ReopenOnboarding);
    }

    ui.add_space(16.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(12.0);
    section_title(ui, palette, "Diagnostics & Logs");
    ui.label(
        RichText::new(format!(
            "Log directory: {}",
            AppConfig::logs_dir().display()
        ))
        .font(FontId::new(11.5, mono_family()))
        .color(palette.ink_muted),
    );
    ui.add_space(8.0);
    if render_capsule(ui, palette, "OPEN LOGS FOLDER", false).clicked() {
        cmds.push(SettingsCommand::OpenLogsDir);
    }
}

pub(crate) fn capture_shortcut_from_input(ctx: &egui::Context) -> Option<Option<String>> {
    ctx.input(|i| {
        if i.key_pressed(Key::Escape) {
            return Some(None);
        }
        let mut mods = Vec::new();
        if i.modifiers.ctrl {
            mods.push("Ctrl");
        }
        if i.modifiers.alt {
            mods.push("Alt");
        }
        if i.modifiers.shift {
            mods.push("Shift");
        }
        if i.modifiers.mac_cmd || (i.modifiers.command && !i.modifiers.ctrl) {
            mods.push("Super");
        }
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } = ev
                && let Some(tok) = key_to_token(*key)
            {
                if mods.is_empty() {
                    return Some(Some(tok.to_string()));
                }
                mods.push(tok);
                return Some(Some(mods.join("+")));
            }
        }
        None
    })
}

fn key_to_token(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Space => "Space",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => return None,
    })
}

/// High-contrast precision slider designed from `ThemeTokens` so track rail, active fill,
/// focus ring, and thumb knob stay crisp on both pale light themes and dark themes.
pub(crate) fn editorial_slider<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    unit: &str,
) -> bool {
    use crate::theme::{to_color32, to_color32_opaque};

    let min_v = (*range.start()).to_f64();
    let max_v = (*range.end()).to_f64();
    let span = (max_v - min_v).abs().max(f64::EPSILON);
    let mut cur = value.to_f64().clamp(min_v, max_v);
    let mut changed = false;

    let accent = to_color32_opaque(palette.tokens.accent.primary);
    let rail_fill = to_color32_opaque(palette.tokens.border.default.mix_rgb(
        palette.tokens.text.secondary,
        if palette.is_dark { 0.14 } else { 0.28 },
    ));
    let rail_border = to_color32_opaque(palette.tokens.border.default.mix_rgb(
        palette.tokens.text.primary,
        if palette.is_dark { 0.12 } else { 0.25 },
    ));
    let thumb_core = to_color32_opaque(palette.tokens.surface.elevated);
    let focus_halo = to_color32(palette.tokens.border.focus.with_alpha(64));
    let readout_bg = to_color32_opaque(palette.tokens.surface.elevated);
    let readout_border = to_color32_opaque(palette.tokens.border.default);

    let row_w = (ui.available_width() - 8.0).clamp(320.0, 560.0);
    let label_w = 216.0;
    let readout_w = 84.0;
    let track_w = (row_w - label_w - readout_w - 20.0).clamp(130.0, 236.0);

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;

        // 1. Clean label column
        ui.allocate_ui_with_layout(
            Vec2::new(label_w, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .font(FontId::new(12.0, mono_family()))
                            .color(palette.ink),
                    )
                    .truncate(),
                );
            },
        );

        // 2. Custom tactile precision rail & circular thumb
        let (slider_rect, resp) =
            ui.allocate_exact_size(Vec2::new(track_w, 24.0), egui::Sense::click_and_drag());
        let pad_x = 8.0;
        let rail_left = slider_rect.left() + pad_x;
        let rail_right = (slider_rect.right() - pad_x).max(rail_left + 16.0);
        let usable_w = rail_right - rail_left;

        let apply_ratio = |t: f64| -> f64 {
            let raw = min_v + t.clamp(0.0, 1.0) * span;
            if Num::INTEGRAL {
                raw.round().clamp(min_v, max_v)
            } else if span <= 1.0 {
                (raw * 100.0).round().clamp(min_v * 100.0, max_v * 100.0) / 100.0
            } else if span <= 30.0 {
                (raw * 10.0).round().clamp(min_v * 10.0, max_v * 10.0) / 10.0
            } else {
                raw.round().clamp(min_v, max_v)
            }
        };

        if (resp.clicked() || resp.dragged())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let t = ((pos.x - rail_left) / usable_w) as f64;
            let next = apply_ratio(t);
            if (next - cur).abs() > 1e-6 {
                cur = next;
                *value = Num::from_f64(cur);
                changed = true;
            }
        }

        if resp.has_focus() {
            let step = if Num::INTEGRAL {
                (span / 40.0).round().max(1.0)
            } else if span <= 1.0 {
                0.02
            } else if span <= 30.0 {
                0.5
            } else {
                (span / 40.0).round().max(1.0)
            };
            let (dec, inc) = ui.input(|i| {
                (
                    i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp),
                )
            });
            if dec || inc {
                let delta = if inc { step } else { -step };
                let next = (cur + delta).clamp(min_v, max_v);
                if (next - cur).abs() > 1e-6 {
                    cur = next;
                    *value = Num::from_f64(cur);
                    changed = true;
                }
            }
        }

        let frac = ((cur - min_v) / span).clamp(0.0, 1.0) as f32;
        let thumb_x = rail_left + frac * usable_w;
        let cy = slider_rect.center().y;
        let rail_h = 5.0;
        let rail_rect = egui::Rect::from_min_max(
            egui::pos2(rail_left, cy - rail_h * 0.5),
            egui::pos2(rail_right, cy + rail_h * 0.5),
        );

        let painter = ui.painter();
        painter.rect_filled(rail_rect, CornerRadius::same(3), rail_fill);
        painter.rect_stroke(
            rail_rect,
            CornerRadius::same(3),
            Stroke::new(0.8, rail_border),
            egui::StrokeKind::Inside,
        );

        if frac > 0.0 {
            let active_rect = egui::Rect::from_min_max(
                rail_rect.min,
                egui::pos2(thumb_x.max(rail_left + 2.0), rail_rect.max.y),
            );
            painter.rect_filled(active_rect, CornerRadius::same(3), accent);
        }

        let active_state = resp.hovered() || resp.dragged() || resp.has_focus();
        let thumb_r = if resp.dragged() || resp.hovered() {
            7.8
        } else {
            6.8
        };
        let center = egui::pos2(thumb_x, cy);
        if active_state {
            painter.circle_filled(center, thumb_r + 4.0, focus_halo);
        }
        painter.circle_filled(center, thumb_r, thumb_core);
        painter.circle_stroke(center, thumb_r, Stroke::new(2.0, accent));
        if resp.dragged() || resp.has_focus() {
            painter.circle_filled(center, 2.2, accent);
        }

        // 3. Bordered monospace value readout
        let formatted = if Num::INTEGRAL {
            if unit.is_empty() {
                format!("{}", cur.round() as i64)
            } else {
                format!("{} {}", cur.round() as i64, unit)
            }
        } else if span <= 2.5 {
            if unit.is_empty() {
                format!("{cur:.2}")
            } else {
                format!("{cur:.2} {unit}")
            }
        } else if unit.is_empty() {
            format!("{cur:.1}")
        } else {
            format!("{cur:.0} {unit}")
        };

        let (readout_rect, _) =
            ui.allocate_exact_size(Vec2::new(readout_w, 22.0), egui::Sense::hover());
        let r_painter = ui.painter();
        r_painter.rect_filled(readout_rect, palette.capsule_radius, readout_bg);
        r_painter.rect_stroke(
            readout_rect,
            palette.capsule_radius,
            Stroke::new(1.0, readout_border),
            egui::StrokeKind::Inside,
        );
        r_painter.text(
            readout_rect.center(),
            egui::Align2::CENTER_CENTER,
            formatted,
            FontId::new(10.5, mono_medium_family()),
            palette.ink,
        );
    });
    ui.add_space(2.0);
    changed
}

fn section_title(ui: &mut egui::Ui, palette: &ThemePalette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(24.0, serif_family()))
            .color(palette.ink),
    );
    ui.add_space(8.0);
}

fn mono_label(ui: &mut egui::Ui, palette: &ThemePalette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.5, mono_family()))
            .color(palette.ink),
    );
}

fn underlined_input(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    value: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let edit = egui::TextEdit::singleline(value)
        .hint_text(hint)
        .font(FontId::new(12.5, mono_family()))
        .text_color(palette.ink)
        .frame(egui::Frame::NONE)
        .desired_width(width);
    let resp = ui.add(edit);
    let rect = resp.rect;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() + 2.0),
            egui::pos2(rect.right(), rect.bottom() + 2.0),
        ],
        palette.hairline_stroke(),
    );
    resp
}

fn render_capsule(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    primary: bool,
) -> egui::Response {
    let (fill, text_col, stroke) = if primary {
        (palette.capsule_bg, palette.capsule_ink, Stroke::NONE)
    } else {
        (
            palette.capsule_alt_bg,
            palette.capsule_alt_ink,
            palette.hairline_stroke(),
        )
    };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(FontId::new(10.5, mono_medium_family()))
                .color(text_col),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(64.0, 28.0)),
    )
}

fn draw_hairline(ui: &mut egui::Ui, color: Color32) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [rect.left_top(), egui::pos2(rect.right(), rect.top())],
        Stroke::new(1.0, color),
    );
}
