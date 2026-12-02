use crate::ai_state::{AiRuntimeUiState, SecretUiState};
use crate::assets::BrandAssets;
use crate::fonts::{broad_sans_family, mono_family, mono_medium_family, serif_family};
use crate::theme::ThemePalette;
use aqiro_core::{
    AiProviderKind, AppConfig, LayoutDensity, SearchMode, ThemeMode, WebSearchEngine,
};
use aqiro_indexer::IndexStats;
use egui::{Align, Color32, CornerRadius, FontId, Key, Layout, Margin, RichText, Stroke, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Layout,
    Search,
    Ai,
    Behavior,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutTarget {
    NextMode,
    PrevMode,
}

pub enum SettingsCommand {
    Close,
    SaveConfig,
    ResetDefaults,
    RebuildIndex,
    ReapplyHotkey,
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
}

pub struct SettingsViewState<'a> {
    pub config: &'a mut AppConfig,
    pub tab: &'a mut SettingsTab,
    pub new_dir_input: &'a mut String,
    pub new_excl_input: &'a mut String,
    pub index_stats: &'a IndexStats,
    pub apps_count: usize,
    pub hotkey_status: &'a str,
    pub mode_shortcut_status: Option<&'a (bool, String)>,
    pub capturing_shortcut: &'a mut Option<ShortcutTarget>,
    pub startup_status: Option<&'a str>,
    pub secrets_ui: &'a mut SecretUiState,
    pub ai_state: &'a AiRuntimeUiState,
    pub brand_assets: &'a mut BrandAssets,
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
            let mut next = state.config.hotkeys.next_mode.clone();
            let mut prev = state.config.hotkeys.prev_mode.clone();
            match target {
                ShortcutTarget::NextMode => next = spec,
                ShortcutTarget::PrevMode => prev = spec,
            }
            cmds.push(SettingsCommand::ApplyModeShortcuts {
                next_mode: next,
                prev_mode: prev,
            });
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
            ui.add_space(8.0);
            if render_capsule(ui, palette, "SAVE", false).clicked() {
                cmds.push(SettingsCommand::SaveConfig);
            }
        });
    });

    ui.add_space(12.0);
    draw_hairline(ui, palette.rule);
    ui.add_space(10.0);

    // Tab Switcher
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
                    (SettingsTab::Ai, "AI & WEB"),
                    (SettingsTab::Behavior, "SHORTCUTS & BEHAVIOR"),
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
                            render_appearance_tab(ui, palette, state.config);
                        }
                        SettingsTab::Layout => render_layout_tab(ui, palette, state.config),
                        SettingsTab::Search => render_search_tab(
                            ui,
                            palette,
                            state.config,
                            state.new_dir_input,
                            state.new_excl_input,
                            state.index_stats,
                            state.apps_count,
                            state.brand_assets,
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

fn render_appearance_tab(ui: &mut egui::Ui, palette: &ThemePalette, config: &mut AppConfig) {
    section_title(ui, palette, "Theme & Typography");
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Color Mode");
        ui.add_space(12.0);
        ui.selectable_value(&mut config.appearance.theme, ThemeMode::Light, "Warm Ivory");
        ui.selectable_value(&mut config.appearance.theme, ThemeMode::Dark, "Charcoal");
        ui.selectable_value(&mut config.appearance.theme, ThemeMode::System, "System");
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Highlight Hex");
        ui.add_space(8.0);
        underlined_input(
            ui,
            palette,
            &mut config.appearance.accent_color,
            "#1E1E1E",
            96.0,
        );
        ui.add_space(8.0);
        for (name, hex) in [
            ("CHARCOAL", "#1E1E1E"),
            ("COBALT", "#2F5FD0"),
            ("TERRACOTTA", "#B84A39"),
            ("SAGE", "#3A6B52"),
            ("PLUM", "#6F4E7C"),
        ] {
            if render_capsule(ui, palette, name, config.appearance.accent_color == hex).clicked() {
                config.appearance.accent_color = hex.to_string();
            }
        }
    });

    ui.add_space(12.0);
    ui.add(egui::Slider::new(&mut config.appearance.opacity, 0.60..=1.0).text("Window Opacity"));
    ui.add(
        egui::Slider::new(&mut config.appearance.blur_intensity, 0.0..=1.0)
            .text("Blur Intensity (Windows)"),
    );
    ui.add(
        egui::Slider::new(&mut config.appearance.border_radius, 0.0..=24.0)
            .text("Frame Radius (0px editorial)"),
    );
    ui.add(egui::Slider::new(&mut config.appearance.font_size, 12.0..=18.0).text("Base Font Size"));
    ui.add(egui::Slider::new(&mut config.appearance.icon_size, 20.0..=32.0).text("Icon Scale"));
    ui.checkbox(
        &mut config.appearance.enable_windows_backdrop,
        "Enable Windows 11 Mica / Acrylic Backdrop",
    );
    ui.checkbox(
        &mut config.appearance.show_animations,
        "Enable Smooth Transitions",
    );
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
    ui.add(egui::Slider::new(&mut config.layout.window_width, 640.0..=1120.0).text("Width (px)"));
    ui.add(egui::Slider::new(&mut config.layout.window_height, 400.0..=760.0).text("Height (px)"));
    ui.add(egui::Slider::new(&mut config.layout.row_height, 38.0..=68.0).text("Row Height (px)"));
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
    index_stats: &IndexStats,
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
    ui.add(egui::Slider::new(&mut config.search.app_priority, 0..=200).text("App Priority"));
    ui.checkbox(
        &mut config.search.enable_file_provider,
        "Enable File & Folder Search",
    );
    ui.add(egui::Slider::new(&mut config.search.file_priority, 0..=200).text("File Priority"));
    ui.add(
        egui::Slider::new(&mut config.search.max_index_depth, 1..=12).text("Max Directory Depth"),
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
        underlined_input(ui, palette, new_dir_input, "Add folder path...", 300.0);
        ui.add_space(8.0);
        if render_capsule(ui, palette, "ADD PATH", true).clicked() {
            let trimmed = new_dir_input.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if !config.search.indexed_directories.contains(&p) {
                    config.search.indexed_directories.push(p);
                }
                new_dir_input.clear();
            }
        }
    });

    ui.add_space(14.0);
    ui.label(
        RichText::new("EXCLUDED FOLDER NAMES")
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
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        underlined_input(
            ui,
            palette,
            new_excl_input,
            "Exclude folder name (e.g. dist)",
            240.0,
        );
        ui.add_space(8.0);
        if render_capsule(ui, palette, "EXCLUDE", false).clicked() {
            let trimmed = new_excl_input.trim().to_string();
            if !trimmed.is_empty() && !config.search.excluded_directories.contains(&trimmed) {
                config.search.excluded_directories.push(trimmed);
                new_excl_input.clear();
            }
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
    ui.add(
        egui::Slider::new(&mut config.ai.web_grounding.max_results, 1..=10)
            .text("Web Results Limit"),
    );
    ui.add(
        egui::Slider::new(
            &mut config.ai.web_grounding.context_char_limit,
            1500..=12000,
        )
        .text("Web Grounding Context Limit (chars)"),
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
    ui.add(egui::Slider::new(&mut config.ai.max_tokens, 128..=4096).text("Max Response Tokens"));
    ui.add(
        egui::Slider::new(&mut config.ai.timeout_secs, 10..=180).text("Request Timeout (seconds)"),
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
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Global Hotkey");
        ui.add_space(8.0);
        underlined_input(
            ui,
            palette,
            &mut config.hotkeys.toggle_launcher,
            "Alt+Space",
            140.0,
        );
        ui.add_space(8.0);
        if render_capsule(ui, palette, "APPLY HOTKEY", true).clicked() {
            cmds.push(SettingsCommand::ReapplyHotkey);
        }
        #[cfg(target_os = "linux")]
        {
            ui.add_space(6.0);
            if render_capsule(ui, palette, "INSTALL GNOME SHORTCUT", false).clicked() {
                cmds.push(SettingsCommand::InstallDesktopShortcut);
            }
        }
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new(hotkey_status)
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
    );

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Next Search Mode");
        ui.add_space(8.0);
        let next_txt = if *capturing_shortcut == Some(ShortcutTarget::NextMode) {
            "Press shortcut (Esc cancel)...".to_string()
        } else {
            config.hotkeys.next_mode.clone()
        };
        ui.label(
            RichText::new(next_txt)
                .font(FontId::new(12.0, mono_medium_family()))
                .color(palette.terracotta),
        );
        ui.add_space(8.0);
        if render_capsule(
            ui,
            palette,
            if *capturing_shortcut == Some(ShortcutTarget::NextMode) {
                "CANCEL"
            } else {
                "CAPTURE NEXT"
            },
            false,
        )
        .clicked()
        {
            *capturing_shortcut = if *capturing_shortcut == Some(ShortcutTarget::NextMode) {
                None
            } else {
                Some(ShortcutTarget::NextMode)
            };
        }
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        mono_label(ui, palette, "Previous Search Mode");
        ui.add_space(8.0);
        let prev_txt = if *capturing_shortcut == Some(ShortcutTarget::PrevMode) {
            "Press shortcut (Esc cancel)...".to_string()
        } else {
            config.hotkeys.prev_mode.clone()
        };
        ui.label(
            RichText::new(prev_txt)
                .font(FontId::new(12.0, mono_medium_family()))
                .color(palette.terracotta),
        );
        ui.add_space(8.0);
        if render_capsule(
            ui,
            palette,
            if *capturing_shortcut == Some(ShortcutTarget::PrevMode) {
                "CANCEL"
            } else {
                "CAPTURE PREV"
            },
            false,
        )
        .clicked()
        {
            *capturing_shortcut = if *capturing_shortcut == Some(ShortcutTarget::PrevMode) {
                None
            } else {
                Some(ShortcutTarget::PrevMode)
            };
        }
        ui.add_space(8.0);
        if render_capsule(ui, palette, "RESTORE DEFAULTS", false).clicked() {
            *capturing_shortcut = None;
            cmds.push(SettingsCommand::RestoreDefaultShortcuts);
        }
    });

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
    ui.add(
        egui::Slider::new(&mut config.behavior.max_results, 10..=500).text("Max Search Results"),
    );
    ui.add(
        egui::Slider::new(&mut config.behavior.search_debounce_ms, 0..=250)
            .text("Search Delay (ms)"),
    );
    ui.checkbox(&mut config.behavior.hide_on_escape, "Hide Window on Escape");
    ui.checkbox(
        &mut config.behavior.hide_on_launch,
        "Hide Window After Launching Result",
    );
    ui.checkbox(
        &mut config.behavior.track_usage_history,
        "Track Usage Frequency for Smarter Ranking",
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

fn capture_shortcut_from_input(ctx: &egui::Context) -> Option<Option<String>> {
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
) {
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
