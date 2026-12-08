use crate::ai_state::AiRuntimeUiState;
use crate::assets::BrandAssets;
use crate::fonts::{
    broad_sans_family, mono_family, mono_medium_family, serif_family, serif_italic_family,
};
use crate::markdown::{MarkdownAction, render_markdown};
use crate::patterns::render_pattern_overlay;
use crate::theme::{ThemePalette, to_color32, to_color32_opaque};
use crate::views::clipboard::{
    ClipboardFilter, ClipboardUiState, filter_clipboard_indices, render_clipboard_bar_controls,
    render_clipboard_mode_body,
};
use crate::views::settings::SettingsTab;
use crate::views::updates::{UpdateUiAction, UpdateUiState, render_update_notification_banner};
use aqiro_core::{
    AiProviderKind, CategoryFilter, IconHint, IntelliStatsSnapshot, LayoutDensity, PatternConfig,
    PatternStyle, ResultAction, ResultCategory, SearchMode, SearchResult, WebSearchEngine,
    WebSearchModeConfig,
};
use aqiro_indexer::IntelliProgressDetails;
use aqiro_providers::files::format_bytes;
use aqiro_providers::provider_for_engine;
use chrono::{Local, TimeZone};
use egui::text::LayoutJob;
use egui::{
    Align, Color32, ColorImage, CornerRadius, FontId, Key, Layout, Margin, RichText, Stroke,
    TextFormat, TextureHandle, TextureOptions, Vec2,
};
use image::imageops::FilterType;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub enum LauncherUiCommand {
    QueryChanged,
    CategorySelected(CategoryFilter),
    ModeSelected(SearchMode),
    EngineSelected(WebSearchEngine),
    SubmitWebSearch {
        engine: WebSearchEngine,
        query: String,
    },
    AiProviderModelSelected(String),
    ToggleAiWebSearch(bool),
    ToggleIntelliSearch(bool),
    ToggleIntelliProgressDetails,
    RefreshIntelliProgressDetails,
    IntelliPendingPage(usize),
    IntelliProgressTab(usize),
    ToggleIntelliProgressSort,
    RetryIntelliWorker,
    RefreshAiModels,
    SubmitAiPrompt {
        prompt: String,
        web_search: bool,
    },
    StopAiGeneration,
    RegenerateAi,
    ClearAiConversation,
    ClipboardFilterSelected(ClipboardFilter),
    ClipboardPasteItem(i64),
    ClipboardPasteText(String),
    ClipboardExtractText(i64),
    ClipboardTogglePin(i64),
    ClipboardDeleteItem(i64),
    ClipboardClearUnpinned,
    ClipboardAskAi(String),
    CopyText(String),
    OpenUrl(String),
    TriggerAction {
        result: Box<SearchResult>,
        action: Box<ResultAction>,
    },
    OpenSettings,
    OpenSettingsTab(SettingsTab),
    RebuildIndex,
    ClearQuery,
    CloseRequested,
    UpdateAction(UpdateUiAction),
}

pub struct LauncherViewState<'a> {
    pub active_mode: SearchMode,
    pub active_engine: WebSearchEngine,
    pub web_search_cfg: &'a WebSearchModeConfig,
    pub ai_provider: AiProviderKind,
    pub active_ai_model: Option<&'a str>,
    pub ai_web_search: bool,
    pub show_ai_citations: bool,
    pub groq_key_configured: bool,
    pub serpapi_key_configured: bool,
    pub ai_state: &'a AiRuntimeUiState,
    pub next_mode_shortcut: &'a str,
    pub prev_mode_shortcut: &'a str,
    pub intelli_shortcut: &'a str,
    pub reduced_motion: bool,
    pub pattern_cfg: &'a PatternConfig,
    pub theme_default_pattern: PatternStyle,

    pub query: &'a mut String,
    pub active_tab: CategoryFilter,
    pub results: &'a [SearchResult],
    pub selected_index: &'a mut usize,
    pub show_actions_drawer: &'a mut bool,
    pub show_preview_pane: bool,
    pub show_category_tabs: bool,
    pub density: LayoutDensity,
    pub row_height: f32,
    pub icon_size: f32,
    pub last_elapsed_ms: f64,
    pub is_indexing: bool,
    pub is_watching: bool,
    pub indexed_files_count: usize,
    pub discovered_apps_count: usize,
    pub hotkey_badge: &'a str,
    pub status_banner: Option<&'a str>,
    pub request_focus_input: &'a mut bool,
    pub intelli_search_enabled: bool,
    pub intelli_stats: Option<&'a IntelliStatsSnapshot>,
    pub show_intelli_progress_details: bool,
    pub intelli_progress_details: Option<&'a IntelliProgressDetails>,
    pub intelli_progress_tab: usize,
    pub intelli_progress_sort_by_extension: bool,
    pub preview_cache_path: &'a mut Option<String>,
    pub preview_cache_text: &'a mut Option<String>,
    pub preview_cache_image: &'a mut Option<TextureHandle>,
    pub app_icons: &'a HashMap<String, TextureHandle>,
    pub brand_assets: &'a mut BrandAssets,
    pub clipboard: ClipboardUiState<'a>,
    pub update_state: &'a UpdateUiState,
    pub background_image: Option<&'a TextureHandle>,
    pub background_image_opacity: f32,
}

const TABS: &[(CategoryFilter, &str)] = &[
    (CategoryFilter::All, "ALL"),
    (CategoryFilter::Apps, "APPS"),
    (CategoryFilter::Files, "FILES"),
    (CategoryFilter::Folders, "FOLDERS"),
    (CategoryFilter::Docs, "DOCS"),
    (CategoryFilter::Images, "IMAGES"),
];

pub fn render_launcher_view(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
) -> Vec<LauncherUiCommand> {
    let mut cmds = Vec::new();
    let scroll_to_selected = handle_keyboard_navigation(ui.ctx(), state, &mut cmds);

    // Optional user-chosen PNG/JPG background wallpaper + adaptive tint + pattern layer
    let panel_rect = ui.max_rect();
    if let Some(bg_tex) = state.background_image {
        let uv = compute_cover_uv(bg_tex.size_vec2(), panel_rect.size());
        let alpha = (state.background_image_opacity.clamp(0.05, 0.85) * 255.0).round() as u8;
        ui.painter().add(
            egui::epaint::RectShape::filled(
                panel_rect,
                palette.panel_radius,
                Color32::from_white_alpha(alpha),
            )
            .with_texture(bg_tex.id(), uv),
        );
    }
    if palette.tokens.background.wallpaper_tint.a > 0 {
        ui.painter().rect_filled(
            panel_rect,
            palette.panel_radius,
            to_color32(palette.tokens.background.wallpaper_tint),
        );
    }
    let phase = if state.pattern_cfg.animate && !state.reduced_motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
        ui.ctx().input(|i| i.time as f32 * 0.6)
    } else {
        0.0
    };
    render_pattern_overlay(
        ui.painter(),
        panel_rect,
        &palette.tokens,
        state.pattern_cfg,
        state.theme_default_pattern,
        phase,
    );

    // Top Header: brand left, sliding 3-mode switcher center-right, settings & close right
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = -2.0;
            ui.label(
                RichText::new("AQIRO")
                    .font(FontId::new(20.0, serif_family()))
                    .color(palette.ink),
            );
            ui.label(
                RichText::new("Everything, one search away.")
                    .font(FontId::new(11.0, mono_family()))
                    .color(palette.ink_muted),
            );
        });

        ui.add_space(14.0);
        render_mode_switcher(ui, palette, state, &mut cmds);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            if render_close_button(ui, palette).clicked() {
                cmds.push(LauncherUiCommand::CloseRequested);
            }
            ui.add_space(10.0);
            if render_capsule_button(ui, palette, "SETTINGS", false)
                .on_hover_text("Open Settings (Ctrl+,)")
                .clicked()
            {
                cmds.push(LauncherUiCommand::OpenSettings);
            }
            if !state.query.is_empty() {
                ui.add_space(6.0);
                if render_capsule_button(ui, palette, "CLEAR", false).clicked() {
                    cmds.push(LauncherUiCommand::ClearQuery);
                }
            }
        });
    });
    ui.add_space(10.0);
    draw_hairline(ui, palette.rule);

    // Search Input Row with mode-adaptive right-side controls
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);

        match state.active_mode {
            SearchMode::Default => {
                paint_search_mark(ui, palette.ink, 18.0);
            }
            SearchMode::SearchEngine => {
                if let Some(tex) = state
                    .brand_assets
                    .search_engine_texture(&ui.ctx().clone(), state.active_engine)
                {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    paint_search_mark(ui, palette.terracotta, 18.0);
                }
            }
            SearchMode::Ai => {
                paint_ai_spark_mark(ui, palette.terracotta, 18.0);
            }
            SearchMode::Clipboard => {
                paint_clipboard_mark(ui, palette.terracotta, 18.0);
            }
        }
        ui.add_space(12.0);

        // Reserve space for mode-specific controls on the right so dropdowns never overlap input
        let reserved_right = match state.active_mode {
            SearchMode::Default => 152.0,
            SearchMode::SearchEngine => 32.0,
            SearchMode::Ai => 310.0,
            SearchMode::Clipboard => 256.0,
        };
        let input_w = (ui.available_width() - reserved_right).max(160.0);
        let hint = match state.active_mode {
            SearchMode::Default => {
                if state.intelli_search_enabled {
                    "Intelli Search: find inside PDFs, screenshots, notes, or filenames..."
                } else {
                    "Search apps, files, ext:pdf, (report OR summary)..."
                }
            }
            SearchMode::SearchEngine => match state.active_engine {
                WebSearchEngine::Google => "Search Google and open in browser...",
                WebSearchEngine::Brave => "Search Brave Search and open in browser...",
                WebSearchEngine::DuckDuckGo => "Search DuckDuckGo and open in browser...",
                WebSearchEngine::Bing => "Search Bing and open in browser...",
            },
            SearchMode::Ai => {
                if state.ai_web_search {
                    "Ask AI with live web search (SerpAPI)..."
                } else {
                    "Ask AI anything (Enter to send)..."
                }
            }
            SearchMode::Clipboard => "Filter clipboard text, screenshots, or extracted OCR text...",
        };

        let edit = egui::TextEdit::singleline(state.query)
            .hint_text(hint)
            .font(FontId::new(17.0, mono_family()))
            .text_color(palette.ink)
            .frame(egui::Frame::NONE)
            .desired_width(input_w);

        let resp = ui.add(edit);
        if *state.request_focus_input {
            resp.request_focus();
            *state.request_focus_input = false;
        }
        if resp.changed() {
            if state.active_mode == SearchMode::Default {
                *state.selected_index = 0;
                cmds.push(LauncherUiCommand::QueryChanged);
            } else if state.active_mode == SearchMode::Clipboard {
                *state.clipboard.selected_index = 0;
            }
        }

        // Right-side mode controls
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            if state.active_mode == SearchMode::Default {
                render_intelli_bar_control(ui, palette, state, &mut cmds);
            } else if state.active_mode == SearchMode::Ai {
                render_ai_bar_controls(ui, palette, state, &mut cmds);
            } else if state.active_mode == SearchMode::Clipboard {
                render_clipboard_bar_controls(ui, palette, &mut state.clipboard, &mut cmds);
            }
        });
    });
    ui.add_space(10.0);
    draw_hairline(ui, palette.rule);

    if state.update_state.active_notification.is_some() {
        for act in render_update_notification_banner(ui, palette, state.update_state, cfg!(windows))
        {
            cmds.push(LauncherUiCommand::UpdateAction(act));
        }
    }

    // Body Content Area (mode-dependent)
    let footer_h = 44.0;
    let body_height = (ui.available_height() - footer_h).max(180.0);
    match state.active_mode {
        SearchMode::Default => {
            render_default_mode_body(
                ui,
                palette,
                state,
                body_height,
                scroll_to_selected,
                &mut cmds,
            );
        }
        SearchMode::SearchEngine => {
            render_search_engine_mode_body(ui, palette, state, body_height, &mut cmds);
        }
        SearchMode::Ai => {
            render_ai_mode_body(ui, palette, state, body_height, &mut cmds);
        }
        SearchMode::Clipboard => {
            render_clipboard_mode_body(
                ui,
                palette,
                state.query,
                &mut state.clipboard,
                body_height,
                &mut cmds,
            );
        }
    }

    // Charcoal Closing Band
    let footer_rect = egui::Rect::from_min_size(
        egui::pos2(panel_rect.left(), panel_rect.bottom() - footer_h),
        Vec2::new(panel_rect.width(), footer_h),
    );
    let footer_inner_w = (footer_rect.width() - 48.0).max(220.0);
    ui.painter()
        .rect_filled(footer_rect, CornerRadius::ZERO, palette.closing_bg);
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
        egui::Frame::new()
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::symmetric(24, 12))
            .show(ui, |ui| {
                ui.set_width(footer_inner_w);
                ui.set_max_width(footer_inner_w);
                ui.horizontal(|ui| {
                    if let Some(banner) = state.status_banner {
                        ui.label(
                            RichText::new(banner)
                                .font(FontId::new(11.5, mono_medium_family()))
                                .color(palette.closing_ink),
                        );
                    } else {
                        let footer_hint = match state.active_mode {
                            SearchMode::Default => format!(
                                "UP/DOWN NAV   ENTER OPEN   {} / {} MODE   ESC HIDE",
                                state.prev_mode_shortcut.to_ascii_uppercase(),
                                state.next_mode_shortcut.to_ascii_uppercase()
                            ),
                            SearchMode::SearchEngine => format!(
                                "ENTER SEARCH WEB   {} / {} MODE   ESC HIDE",
                                state.prev_mode_shortcut.to_ascii_uppercase(),
                                state.next_mode_shortcut.to_ascii_uppercase()
                            ),
                            SearchMode::Ai => format!(
                                "ENTER ASK AI   {} / {} MODE   ESC HIDE",
                                state.prev_mode_shortcut.to_ascii_uppercase(),
                                state.next_mode_shortcut.to_ascii_uppercase()
                            ),
                            SearchMode::Clipboard => format!(
                                "UP/DOWN NAV   ENTER PASTE   {} / {} MODE   ESC HIDE",
                                state.prev_mode_shortcut.to_ascii_uppercase(),
                                state.next_mode_shortcut.to_ascii_uppercase()
                            ),
                        };
                        ui.label(
                            RichText::new(footer_hint)
                                .font(FontId::new(10.5, mono_family()))
                                .color(palette.closing_muted),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !state.hotkey_badge.is_empty() {
                            ui.label(
                                RichText::new(state.hotkey_badge.to_ascii_uppercase())
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.closing_ink),
                            );
                        }
                        if state.active_mode == SearchMode::Default && !state.results.is_empty() {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} RESULTS ({:.1} MS)",
                                    state.results.len(),
                                    state.last_elapsed_ms
                                ))
                                .font(FontId::new(10.5, mono_family()))
                                .color(palette.closing_muted),
                            );
                        } else if state.active_mode == SearchMode::Ai {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(
                                    state.ai_provider.display_name().to_ascii_uppercase(),
                                )
                                .font(FontId::new(10.5, mono_family()))
                                .color(palette.closing_muted),
                            );
                        } else if state.active_mode == SearchMode::Clipboard {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(format!("{} CLIPS", state.clipboard.entries.len()))
                                    .font(FontId::new(10.5, mono_family()))
                                    .color(palette.closing_muted),
                            );
                        }
                    });
                });
            });
    });

    cmds
}

fn format_mode_shortcut_hint(prev: &str, next: &str) -> String {
    if prev.eq_ignore_ascii_case("Alt+Left") && next.eq_ignore_ascii_case("Alt+Right") {
        "ALT + ← / →".to_string()
    } else {
        format!(
            "{} / {}",
            prev.to_ascii_uppercase(),
            next.to_ascii_uppercase()
        )
    }
}

fn render_mode_switcher(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    // Only the painted indicator moves; the switcher and surrounding layout
    // keep fixed dimensions throughout the short transition.
    let slide_duration = if state.reduced_motion { 0.0 } else { 0.18 };
    let active_pos = ui.ctx().animate_value_with_time(
        ui.make_persistent_id("launcher_mode_slide"),
        state.active_mode.index() as f32,
        slide_duration,
    );

    let item_w = 82.0;
    let item_h = 27.0;
    let total_w = item_w * SearchMode::ALL.len() as f32;

    ui.allocate_ui_with_layout(
        Vec2::new(total_w, item_h + 15.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;

            let (track_rect, _) =
                ui.allocate_exact_size(Vec2::new(total_w, item_h), egui::Sense::hover());
            let painter = ui.painter_at(track_rect.expand(1.0));

            painter.rect_filled(track_rect, palette.capsule_radius, palette.capsule_alt_bg);

            // Active mode pill marks the selected segment.
            let indicator_x = track_rect.left() + active_pos * item_w;
            let indicator_rect = egui::Rect::from_min_size(
                egui::pos2(indicator_x, track_rect.top()),
                Vec2::new(item_w, item_h),
            );
            painter.rect_filled(indicator_rect, palette.capsule_radius, palette.capsule_bg);
            painter.rect_stroke(
                track_rect,
                palette.capsule_radius,
                palette.hairline_stroke(),
                egui::StrokeKind::Inside,
            );

            for mode in SearchMode::ALL {
                let idx = mode.index() as f32;
                let rect = egui::Rect::from_min_size(
                    egui::pos2(track_rect.left() + idx * item_w, track_rect.top()),
                    Vec2::new(item_w, item_h),
                );
                let resp = ui.interact(
                    rect,
                    ui.make_persistent_id(("mode_pill", mode.index())),
                    egui::Sense::click(),
                );
                let active = state.active_mode == mode;
                resp.widget_info(|| {
                    let mut info = egui::WidgetInfo::labeled(
                        egui::accesskit::Role::RadioButton,
                        ui.is_enabled(),
                        mode.label(),
                    );
                    info.selected = Some(active);
                    info
                });
                let text_col = if active {
                    palette.capsule_ink
                } else if resp.hovered() {
                    palette.ink
                } else {
                    palette.capsule_alt_ink
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    mode.short_label(),
                    FontId::new(10.5, mono_medium_family()),
                    text_col,
                );
                if resp.clicked() && !active {
                    cmds.push(LauncherUiCommand::ModeSelected(mode));
                }
                resp.on_hover_text(format!(
                    "{} ({} / {})",
                    mode.label(),
                    state.prev_mode_shortcut,
                    state.next_mode_shortcut
                ));
            }

            let shortcut_hint =
                format_mode_shortcut_hint(state.prev_mode_shortcut, state.next_mode_shortcut);
            ui.label(
                RichText::new(shortcut_hint)
                    .font(FontId::new(10.5, mono_family()))
                    .color(palette.ink_muted),
            );
        },
    );
}

fn render_ai_bar_controls(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    // Refresh models compact button
    let refresh_btn = egui::Button::new(
        RichText::new(if state.ai_state.models_loading {
            "..."
        } else {
            "↻"
        })
        .font(FontId::new(12.0, mono_medium_family()))
        .color(palette.capsule_alt_ink),
    )
    .fill(palette.capsule_alt_bg)
    .stroke(palette.hairline_stroke())
    .corner_radius(palette.capsule_radius)
    .min_size(Vec2::new(26.0, 26.0));
    if ui
        .add(refresh_btn)
        .on_hover_text("Refresh available models")
        .clicked()
    {
        cmds.push(LauncherUiCommand::RefreshAiModels);
    }

    ui.add_space(4.0);

    // Model dropdown on the right side of search input
    let models = state.ai_state.models_for(state.ai_provider);
    let selected_display = if state.ai_state.models_loading && models.is_empty() {
        "Loading models...".to_string()
    } else if let Some(cur) = state.active_ai_model {
        truncate_middle(cur, 22)
    } else if models.is_empty() {
        "No models".to_string()
    } else {
        "Select model".to_string()
    };

    egui::ComboBox::from_id_salt("ai_model_picker")
        .selected_text(
            RichText::new(selected_display)
                .font(FontId::new(11.0, mono_medium_family()))
                .color(palette.ink),
        )
        .width(156.0)
        .show_ui(ui, |ui| {
            if state.ai_state.models_loading {
                ui.label(
                    RichText::new("Loading models...")
                        .font(FontId::new(11.0, mono_family()))
                        .color(palette.ink_muted),
                );
            }
            if models.is_empty() && !state.ai_state.models_loading {
                let msg = state
                    .ai_state
                    .models_error
                    .as_deref()
                    .unwrap_or("No compatible chat models found.");
                ui.label(
                    RichText::new(msg)
                        .font(FontId::new(11.0, mono_family()))
                        .color(palette.ink_muted),
                );
                if ui.button("Open AI Settings").clicked() {
                    cmds.push(LauncherUiCommand::OpenSettingsTab(SettingsTab::Ai));
                }
            }
            for m in models {
                let selected = state.active_ai_model == Some(m.id.as_str());
                if ui
                    .selectable_label(
                        selected,
                        RichText::new(&m.display_name).font(FontId::new(11.0, mono_family())),
                    )
                    .clicked()
                {
                    cmds.push(LauncherUiCommand::AiProviderModelSelected(m.id.clone()));
                }
            }
        });

    ui.add_space(6.0);

    // Compact "Search the web" toggle pill (default Off)
    let web_on = state.ai_web_search;
    let (fill, fg, stroke) = if web_on {
        (palette.terracotta, palette.capsule_ink, Stroke::NONE)
    } else {
        (
            palette.capsule_alt_bg,
            palette.capsule_alt_ink,
            palette.hairline_stroke(),
        )
    };
    let toggle_btn = egui::Button::new(
        RichText::new("SEARCH THE WEB")
            .font(FontId::new(10.5, mono_medium_family()))
            .color(fg),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(palette.capsule_radius)
    .min_size(Vec2::new(96.0, 26.0));
    if ui
        .add(toggle_btn)
        .on_hover_text("Ground AI answers with SerpAPI live web search")
        .clicked()
    {
        cmds.push(LauncherUiCommand::ToggleAiWebSearch(!web_on));
    }
}

fn render_intelli_bar_control(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    let on = state.intelli_search_enabled;
    let (fill, fg, stroke) = if on {
        (palette.terracotta, palette.capsule_ink, Stroke::NONE)
    } else {
        (
            palette.capsule_alt_bg,
            palette.capsule_alt_ink,
            palette.hairline_stroke(),
        )
    };
    let toggle_btn = egui::Button::new(
        RichText::new(if on {
            "INTELLI SEARCH  ON"
        } else {
            "INTELLI SEARCH"
        })
        .font(FontId::new(10.5, mono_medium_family()))
        .color(fg),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(palette.capsule_radius)
    .min_size(Vec2::new(118.0, 26.0));

    if ui
        .add(toggle_btn)
        .on_hover_text(format!(
            "Intelli Search ({}) — Search inside selected PDFs, images, and documents.",
            state.intelli_shortcut
        ))
        .clicked()
    {
        cmds.push(LauncherUiCommand::ToggleIntelliSearch(!on));
    }
}

fn render_default_mode_body(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
    mut body_height: f32,
    scroll_to_selected: bool,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    // View toggle capsule strip & live index readout
    if state.show_category_tabs {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            egui::Frame::new()
                .fill(palette.capsule_alt_bg)
                .stroke(palette.hairline_stroke())
                .corner_radius(palette.capsule_radius)
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for &(tab, label) in TABS {
                        let active = state.active_tab == tab;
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
                                .font(FontId::new(11.0, mono_medium_family()))
                                .color(text_col),
                        )
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(palette.capsule_radius)
                        .min_size(Vec2::new(58.0, 27.0));
                        if ui.add(btn).clicked() {
                            cmds.push(LauncherUiCommand::CategorySelected(tab));
                        }
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(24.0);
                let intelli_failure_detail = state.intelli_stats.and_then(|stats| {
                    matches!(stats.stage, aqiro_core::IntelliIndexingStage::Failed)
                        .then(|| stats.status_detail.clone())
                });
                let index_label = if state.is_indexing {
                    "INDEXING".to_string()
                } else if state.intelli_search_enabled {
                    if let Some(stats) = state.intelli_stats {
                        if stats.is_paused {
                            format!("{} DOCS (PAUSED)", stats.total_indexed_documents)
                        } else if !matches!(stats.stage, aqiro_core::IntelliIndexingStage::Idle) {
                            format!(
                                "{} DOCS ({})",
                                stats.total_indexed_documents,
                                stats.stage.label()
                            )
                        } else {
                            format!(
                                "{} APPS, {} FILES, {} INTELLI",
                                state.discovered_apps_count,
                                state.indexed_files_count,
                                stats.total_indexed_documents
                            )
                        }
                    } else {
                        format!(
                            "{} APPS, {} FILES (INTELLI)",
                            state.discovered_apps_count, state.indexed_files_count
                        )
                    }
                } else if state.is_watching {
                    format!(
                        "{} APPS, {} FILES (LIVE)",
                        state.discovered_apps_count, state.indexed_files_count
                    )
                } else {
                    format!(
                        "{} APPS, {} FILES",
                        state.discovered_apps_count, state.indexed_files_count
                    )
                };
                let index_status = ui.add(
                    egui::Label::new(
                        RichText::new(index_label)
                            .font(FontId::new(11.0, broad_sans_family()))
                            .color(palette.ink_muted),
                    )
                    .sense(egui::Sense::click()),
                );
                if index_status.clicked() && state.intelli_search_enabled {
                    cmds.push(LauncherUiCommand::ToggleIntelliProgressDetails);
                }
                let status_hover = intelli_failure_detail.or_else(|| {
                    state
                        .intelli_search_enabled
                        .then(|| "Click to view IntelliSearch indexing progress".to_string())
                });
                if let Some(detail) = status_hover {
                    index_status.on_hover_text(detail);
                }
                if let Some(stats) = state.intelli_stats {
                    let remaining = stats
                        .queued_jobs
                        .saturating_add(usize::from(stats.active_file.is_some()));
                    let completed = stats.batch_completed.max(stats.total_indexed_documents);
                    let total = stats.batch_total.max(completed.saturating_add(remaining));
                    let show_bar = total > 0
                        && (remaining > 0
                            || matches!(
                                stats.stage,
                                aqiro_core::IntelliIndexingStage::Discovering
                                    | aqiro_core::IntelliIndexingStage::Extracting
                                    | aqiro_core::IntelliIndexingStage::ProcessingOcr
                                    | aqiro_core::IntelliIndexingStage::GeneratingEmbeddings
                                    | aqiro_core::IntelliIndexingStage::UpdatingIndex
                            ));
                    if show_bar {
                        let fraction = (completed.min(total) as f32 / total as f32).clamp(0.0, 1.0);
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(82.0)
                                .desired_height(5.0),
                        )
                        .on_hover_text(format!(
                            "{}: {} of {} files",
                            stats.stage.label(),
                            completed.min(total),
                            total
                        ));
                    }
                }
                if let Some(stats) = state.intelli_stats
                    && stats.stage == aqiro_core::IntelliIndexingStage::Failed
                    && ui.small_button("RETRY").clicked()
                {
                    cmds.push(LauncherUiCommand::RetryIntelliWorker);
                }
            });
        });
        if state.show_intelli_progress_details {
            render_intelli_progress_panel(ui, palette, state, cmds);
            body_height = (body_height - 280.0).max(140.0);
        }
        ui.add_space(10.0);
        draw_hairline(ui, palette.rule);
        body_height = (body_height - 54.0).max(140.0);
    }

    if state.results.is_empty() {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), body_height),
            Layout::top_down(Align::LEFT),
            |ui| {
                render_empty_state(ui, palette, state, cmds);
            },
        );
    } else {
        if *state.selected_index >= state.results.len() {
            *state.selected_index = 0;
        }
        let show_right = state.show_preview_pane && state.density == LayoutDensity::Expanded;
        let total_w = ui.available_width();
        let left_w = if show_right {
            (total_w * 0.57).max(300.0)
        } else {
            total_w
        };

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, body_height),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, body_height),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("results_scroll")
                            .max_height(body_height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (idx, item) in state.results.iter().enumerate() {
                                    let is_selected = idx == *state.selected_index;
                                    let clicked = render_result_row(
                                        ui,
                                        palette,
                                        idx,
                                        item,
                                        is_selected,
                                        state.row_height,
                                        state.icon_size,
                                        state.density,
                                        state.app_icons,
                                        is_selected && scroll_to_selected,
                                    );
                                    if clicked == RowClick::Select {
                                        *state.selected_index = idx;
                                    } else if clicked == RowClick::Activate {
                                        *state.selected_index = idx;
                                        if let Some(action) = item.primary_action().cloned() {
                                            cmds.push(LauncherUiCommand::TriggerAction {
                                                result: Box::new(item.clone()),
                                                action: Box::new(action),
                                            });
                                        }
                                    }
                                }
                            });
                    },
                );

                if show_right {
                    let rect = ui.available_rect_before_wrap();
                    ui.painter().line_segment(
                        [rect.left_top(), rect.left_bottom()],
                        palette.hairline_stroke(),
                    );
                    let right_w = ui.available_width();
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, body_height),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            if let Some(selected) =
                                state.results.get(*state.selected_index).cloned()
                            {
                                render_preview_and_actions(ui, palette, &selected, state, cmds);
                            }
                        },
                    );
                }
            },
        );
    }
}

fn render_intelli_progress_panel(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    egui::Frame::new()
        .fill(palette.capsule_alt_bg)
        .stroke(palette.hairline_stroke())
        .corner_radius(palette.capsule_radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("INTELLI SEARCH PROGRESS")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                if let Some(stats) = state.intelli_stats {
                    ui.label(
                        RichText::new(stats.stage.label().to_ascii_uppercase())
                            .font(FontId::new(10.5, mono_medium_family()))
                            .color(palette.accent_ink),
                    );
                    if !stats.status_detail.is_empty() {
                        ui.label(
                            RichText::new(&stats.status_detail)
                                .font(FontId::new(10.0, mono_family()))
                                .color(palette.ink_muted),
                        );
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if render_panel_icon_button(
                        ui,
                        palette,
                        22.0,
                        "Close progress panel",
                        "Close panel",
                        palette.danger,
                        |painter, center, stroke| paint_close_glyph(painter, center, 3.8, stroke),
                    )
                    .clicked()
                    {
                        cmds.push(LauncherUiCommand::ToggleIntelliProgressDetails);
                    }
                    if render_panel_icon_button(
                        ui,
                        palette,
                        22.0,
                        "Refresh progress details",
                        "Refresh",
                        palette.accent_ink,
                        |painter, center, stroke| {
                            paint_refresh_glyph(painter, center, 4.6, stroke);
                        },
                    )
                    .clicked()
                    {
                        cmds.push(LauncherUiCommand::RefreshIntelliProgressDetails);
                    }
                });
            });

            if let Some(stats) = state.intelli_stats {
                if let Some(path) = &stats.active_file {
                    ui.label(
                        RichText::new(format!("CURRENT: {path}"))
                            .font(FontId::new(10.0, mono_family()))
                            .color(palette.ink),
                    );
                }
                ui.horizontal(|ui| {
                    let remaining = stats
                        .queued_jobs
                        .saturating_add(usize::from(stats.active_file.is_some()));
                    let completed = stats.batch_completed.max(stats.total_indexed_documents);
                    let total = stats.batch_total.max(completed.saturating_add(remaining));
                    ui.label(
                        RichText::new(format!(
                            "INDEXED: {} docs  •  QUEUED: {}  •  FILE: {}/{}",
                            stats.total_indexed_documents,
                            stats.queued_jobs,
                            completed.min(total),
                            total
                        ))
                        .font(FontId::new(10.0, mono_family()))
                        .color(palette.ink_muted),
                    );
                });
            }

            let Some(details) = state.intelli_progress_details else {
                ui.label("Queue details are not available yet.");
                return;
            };
            ui.horizontal(|ui| {
                let completed_total = state
                    .intelli_stats
                    .map(|stats| stats.total_indexed_documents)
                    .unwrap_or(details.recently_completed_files.len());
                let failed_total = state
                    .intelli_stats
                    .map(|stats| stats.failures.len())
                    .unwrap_or(0);
                for (tab, label) in [
                    (0, format!("PENDING ({})", details.pending_total)),
                    (1, format!("COMPLETED ({completed_total})")),
                    (2, format!("FAILED ({failed_total})")),
                ] {
                    if ui
                        .selectable_label(state.intelli_progress_tab == tab, label)
                        .clicked()
                    {
                        cmds.push(LauncherUiCommand::IntelliProgressTab(tab));
                    }
                }
                if ui
                    .small_button(if state.intelli_progress_sort_by_extension {
                        "SORT: EXTENSION"
                    } else {
                        "SORT: QUEUE"
                    })
                    .clicked()
                {
                    cmds.push(LauncherUiCommand::ToggleIntelliProgressSort);
                }
            });

            if state.intelli_progress_tab == 0 {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if state.intelli_progress_sort_by_extension {
                            "PENDING FILES · SORTED BY EXTENSION ON THIS PAGE"
                        } else {
                            "PENDING FILES · QUEUE ORDER"
                        })
                        .font(FontId::new(10.0, broad_sans_family()))
                        .color(palette.ink_muted),
                    );
                    if details.pending_total > details.pending_page_size {
                        let previous = details
                            .pending_offset
                            .saturating_sub(details.pending_page_size);
                        if ui
                            .add_enabled(details.pending_offset > 0, egui::Button::new("PREV"))
                            .clicked()
                        {
                            cmds.push(LauncherUiCommand::IntelliPendingPage(
                                previous / details.pending_page_size.max(1),
                            ));
                        }
                        let page = details.pending_offset / details.pending_page_size.max(1) + 1;
                        let pages = details
                            .pending_total
                            .div_ceil(details.pending_page_size.max(1));
                        ui.label(format!("{page}/{pages}"));
                        let next = details.pending_offset + details.pending_page_size;
                        if ui
                            .add_enabled(next < details.pending_total, egui::Button::new("NEXT"))
                            .clicked()
                        {
                            cmds.push(LauncherUiCommand::IntelliPendingPage(
                                next / details.pending_page_size.max(1),
                            ));
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .show(ui, |ui| {
                        if details.pending_files.is_empty() {
                            ui.label("No files are waiting in the queue.");
                        } else {
                            for (idx, path) in details.pending_files.iter().enumerate() {
                                let label = if details.pending_offset == 0 && idx == 0 {
                                    format!(
                                        "{}  {}",
                                        if state.intelli_progress_sort_by_extension {
                                            "FILE"
                                        } else {
                                            "NEXT"
                                        },
                                        path.display()
                                    )
                                } else {
                                    format!("       {}", path.display())
                                };
                                ui.label(
                                    RichText::new(label)
                                        .font(FontId::new(10.0, mono_family()))
                                        .color(palette.ink),
                                );
                            }
                        }
                    });
            } else if state.intelli_progress_tab == 1 {
                ui.label(
                    RichText::new("RECENTLY COMPLETED · MOST RECENT 10")
                        .font(FontId::new(10.0, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                egui::ScrollArea::vertical()
                    .max_height(190.0)
                    .show(ui, |ui| {
                        if details.recently_completed_files.is_empty() {
                            ui.label("No files completed yet.");
                        } else {
                            for path in &details.recently_completed_files {
                                ui.label(
                                    RichText::new(path.display().to_string())
                                        .font(FontId::new(10.0, mono_family()))
                                        .color(palette.ink),
                                );
                            }
                        }
                    });
            } else {
                let mut failures: Vec<_> = state
                    .intelli_stats
                    .map(|stats| stats.failures.iter().collect())
                    .unwrap_or_default();
                if state.intelli_progress_sort_by_extension {
                    failures.sort_by_cached_key(|failure| {
                        (
                            Path::new(&failure.path)
                                .extension()
                                .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                                .unwrap_or_default(),
                            failure.path.to_ascii_lowercase(),
                        )
                    });
                }
                ui.label(
                    RichText::new(format!("FAILED FILES · MOST RECENT {}", failures.len()))
                        .font(FontId::new(10.0, broad_sans_family()))
                        .color(palette.danger),
                );
                egui::ScrollArea::vertical()
                    .max_height(190.0)
                    .show(ui, |ui| {
                        if failures.is_empty() {
                            ui.label("No failed files.");
                        } else {
                            ui.label(
                                RichText::new("PATH — REASON")
                                    .font(FontId::new(10.0, mono_medium_family()))
                                    .color(palette.ink_muted),
                            );
                            for failure in failures {
                                ui.label(
                                    RichText::new(format!("{} — {}", failure.path, failure.reason))
                                        .font(FontId::new(10.0, mono_family()))
                                        .color(palette.danger),
                                );
                            }
                        }
                    });
            }
        });
}

fn render_search_engine_mode_body(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
    body_height: f32,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    let ctx = ui.ctx().clone();
    let enabled_engines = state.web_search_cfg.active_engines();
    let active_engine = state.active_engine;
    let query_trimmed = state.query.trim().to_string();
    let active_url = provider_for_engine(active_engine).build_url(&query_trimmed);
    let viewport_w = ui.available_width();
    let content_w = (viewport_w - 48.0).max(300.0);

    ui.allocate_ui_with_layout(
        Vec2::new(viewport_w, body_height),
        Layout::top_down(Align::LEFT),
        |ui| {
            egui::Frame::new()
                .inner_margin(Margin {
                    left: 24,
                    right: 24,
                    top: 20,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    ui.set_width(content_w);
                    ui.set_max_width(content_w);

                    // Active Engine Hero Card (symmetric flush width)
                    let hero_inner_w = (content_w - 38.0).max(240.0);
                    egui::Frame::new()
                        .fill(palette.parchment)
                        .stroke(palette.hairline_stroke())
                        .corner_radius(CornerRadius::ZERO)
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.set_width(hero_inner_w);
                            ui.set_max_width(hero_inner_w);
                            ui.horizontal(|ui| {
                                if let Some(tex) =
                                    state.brand_assets.search_engine_texture(&ctx, active_engine)
                                {
                                    let (r, _) = ui.allocate_exact_size(
                                        Vec2::splat(42.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().image(
                                        tex.id(),
                                        r,
                                        egui::Rect::from_min_max(
                                            egui::Pos2::ZERO,
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        Color32::WHITE,
                                    );
                                    ui.add_space(14.0);
                                }

                                let action_reserve = if query_trimmed.is_empty() { 8.0 } else { 156.0 };
                                let info_w = (hero_inner_w - 58.0 - action_reserve).max(160.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(info_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_width(info_w);
                                        ui.set_max_width(info_w);
                                        ui.label(
                                            RichText::new("WEB SEARCH ENGINE")
                                                .font(FontId::new(10.0, broad_sans_family()))
                                                .color(palette.accent_ink),
                                        );
                                        ui.label(
                                            RichText::new(active_engine.display_name())
                                                .font(FontId::new(26.0, serif_family()))
                                                .color(palette.ink),
                                        );
                                        let sub = if query_trimmed.is_empty() {
                                            "Type a query above and press Enter to open results in your default browser.".to_string()
                                        } else {
                                            format!(
                                                "Press Enter to search \"{}\" in your browser",
                                                truncate_middle(&query_trimmed, 46)
                                            )
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(sub)
                                                    .font(FontId::new(11.5, mono_family()))
                                                    .color(palette.ink_muted),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !query_trimmed.is_empty()
                                        && render_capsule_button(ui, palette, "SEARCH BROWSER", true)
                                            .clicked()
                                    {
                                        cmds.push(LauncherUiCommand::SubmitWebSearch {
                                            engine: active_engine,
                                            query: query_trimmed.clone(),
                                        });
                                    }
                                });
                            });

                            if let Some(url) = &active_url {
                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(truncate_middle(url, 86))
                                            .font(FontId::new(10.5, mono_family()))
                                            .color(palette.ink_muted),
                                    )
                                    .wrap(),
                                );
                            }
                        });

                    ui.add_space(18.0);
                    ui.label(
                        RichText::new("AVAILABLE SEARCH PROVIDERS")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(8.0);

                    // Equal-width provider cards aligned flush and level on top baseline
                    let count = enabled_engines.len().max(1);
                    let cols = count.min(4);
                    let gap = 10.0;
                    let card_outer_w = ((content_w - gap * (cols as f32 - 1.0)) / cols as f32)
                        .floor()
                        .max(110.0);
                    let card_inner_w = (card_outer_w - 26.0).max(84.0);
                    let card_inner_h = 36.0;

                    for row_engines in enabled_engines.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for &engine in row_engines {
                                let is_sel = engine == active_engine;
                                let stroke = if is_sel {
                                    Stroke::new(1.5, palette.terracotta)
                                } else {
                                    palette.hairline_stroke()
                                };
                                let fill = if is_sel {
                                    palette.capsule_alt_bg
                                } else {
                                    palette.canvas
                                };
                                let resp = egui::Frame::new()
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::ZERO)
                                    .inner_margin(Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(card_inner_w, card_inner_h),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                if let Some(tex) = state
                                                    .brand_assets
                                                    .search_engine_texture(&ctx, engine)
                                                {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        Vec2::splat(22.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().image(
                                                        tex.id(),
                                                        r,
                                                        egui::Rect::from_min_max(
                                                            egui::Pos2::ZERO,
                                                            egui::pos2(1.0, 1.0),
                                                        ),
                                                        Color32::WHITE,
                                                    );
                                                    ui.add_space(8.0);
                                                }
                                                let label_w = (card_inner_w - 30.0).max(48.0);
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(label_w, card_inner_h),
                                                    Layout::top_down(Align::LEFT),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.y = 2.0;
                                                        ui.add_space(2.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(
                                                                    engine.display_name(),
                                                                )
                                                                .font(FontId::new(
                                                                    12.0,
                                                                    mono_medium_family(),
                                                                ))
                                                                .color(palette.ink),
                                                            )
                                                            .truncate(),
                                                        );
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(if is_sel {
                                                                    "ACTIVE"
                                                                } else {
                                                                    "SELECT"
                                                                })
                                                                .font(FontId::new(
                                                                    10.5,
                                                                    broad_sans_family(),
                                                                ))
                                                                .color(if is_sel {
                                                                    palette.terracotta
                                                                } else {
                                                                    palette.ink_muted
                                                                }),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                            },
                                        );
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.double_clicked() && !query_trimmed.is_empty() {
                                    cmds.push(LauncherUiCommand::SubmitWebSearch {
                                        engine,
                                        query: query_trimmed.clone(),
                                    });
                                } else if resp.clicked() {
                                    cmds.push(LauncherUiCommand::EngineSelected(engine));
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
        },
    );
}

fn render_ai_mode_body(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
    body_height: f32,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    let is_streaming = state.ai_state.is_streaming();
    let has_turns = !state.ai_state.turns.is_empty();

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), body_height),
        Layout::top_down(Align::LEFT),
        |ui| {
            // Compact AI Toolbar
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                let provider_label = state.ai_provider.display_name().to_ascii_uppercase();
                let model_label = state.active_ai_model.unwrap_or("NO MODEL SELECTED");
                ui.label(
                    RichText::new(format!("{provider_label}  ·  {model_label}"))
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                if state.ai_web_search {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("WEB GROUNDED (SERPAPI)")
                            .font(FontId::new(10.0, mono_medium_family()))
                            .color(palette.accent_ink),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(24.0);
                    if has_turns
                        && render_capsule_button(ui, palette, "CLEAR CHAT", false).clicked()
                    {
                        cmds.push(LauncherUiCommand::ClearAiConversation);
                    }
                    if is_streaming {
                        ui.add_space(6.0);
                        if render_capsule_button(ui, palette, "STOP", true).clicked() {
                            cmds.push(LauncherUiCommand::StopAiGeneration);
                        }
                    } else if has_turns {
                        ui.add_space(6.0);
                        if render_capsule_button(ui, palette, "REGENERATE", false).clicked() {
                            cmds.push(LauncherUiCommand::RegenerateAi);
                        }
                        if let Some(last) = state.ai_state.turns.last()
                            && !last.answer.is_empty()
                        {
                            ui.add_space(6.0);
                            if render_capsule_button(ui, palette, "COPY", false).clicked() {
                                cmds.push(LauncherUiCommand::CopyText(last.answer.clone()));
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
            draw_hairline(ui, palette.rule);

            let scroll_h = (body_height - 42.0).max(120.0);
            let viewport_w = ui.available_width();
            let content_w = (viewport_w - 64.0).max(240.0);

            egui::ScrollArea::vertical()
                .id_salt("ai_conversation_scroll")
                .max_width(viewport_w)
                .max_height(scroll_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .stick_to_bottom(is_streaming)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin {
                            left: 24,
                            right: 32,
                            top: 12,
                            bottom: 12,
                        })
                        .show(ui, |ui| {
                            ui.set_width(content_w);
                            ui.set_max_width(content_w);

                            if !has_turns {
                                render_ai_empty_state(ui, palette, state, content_w, cmds);
                                return;
                            }

                            let total_turns = state.ai_state.turns.len();
                            for (idx, turn) in state.ai_state.turns.iter().enumerate() {
                                // User Question Card strictly bounded inside content_w
                                let card_inner_w = (content_w - 28.0).max(200.0);
                                egui::Frame::new()
                                    .fill(palette.parchment)
                                    .stroke(palette.hairline_stroke())
                                    .corner_radius(CornerRadius::ZERO)
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(card_inner_w);
                                        ui.set_max_width(card_inner_w);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("TURN {:02}", idx + 1))
                                                    .font(FontId::new(10.5, broad_sans_family()))
                                                    .color(palette.accent_ink),
                                            );
                                            ui.add_space(8.0);
                                            ui.label(
                                                RichText::new(&turn.model)
                                                    .font(FontId::new(10.5, mono_family()))
                                                    .color(palette.ink_muted),
                                            );
                                            if turn.web_grounded {
                                                ui.add_space(8.0);
                                                ui.label(
                                                    RichText::new("WEB SEARCH")
                                                        .font(FontId::new(
                                                            10.5,
                                                            mono_medium_family(),
                                                        ))
                                                        .color(palette.accent_ink),
                                                );
                                            }
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if !turn.answer.is_empty()
                                                        && !turn.is_streaming
                                                        && render_capsule_button(
                                                            ui, palette, "COPY", false,
                                                        )
                                                        .clicked()
                                                    {
                                                        cmds.push(LauncherUiCommand::CopyText(
                                                            turn.answer.clone(),
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&turn.question)
                                                    .font(FontId::new(14.0, serif_family()))
                                                    .color(palette.ink),
                                            )
                                            .wrap(),
                                        );
                                    });

                                ui.add_space(10.0);

                                if turn.is_searching_web {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("Searching the web via SerpAPI...")
                                                .font(FontId::new(12.0, mono_medium_family()))
                                                .color(palette.accent_ink),
                                        )
                                        .wrap(),
                                    );
                                } else if turn.is_streaming && turn.answer.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "Generating response with {}...",
                                                turn.model
                                            ))
                                            .font(FontId::new(12.0, mono_medium_family()))
                                            .color(palette.ink_muted),
                                        )
                                        .wrap(),
                                    );
                                }

                                if let Some(err) = &turn.error {
                                    let err_inner_w = (content_w - 24.0).max(200.0);
                                    egui::Frame::new()
                                        .fill(palette.canvas)
                                        .stroke(Stroke::new(1.0, palette.danger))
                                        .corner_radius(CornerRadius::ZERO)
                                        .inner_margin(Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.set_width(err_inner_w);
                                            ui.set_max_width(err_inner_w);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(err)
                                                        .font(FontId::new(
                                                            12.0,
                                                            mono_medium_family(),
                                                        ))
                                                        .color(palette.danger),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(8.0);
                                            ui.horizontal_wrapped(|ui| {
                                                if (turn.missing_groq_key
                                                    || turn.missing_serpapi_key)
                                                    && render_capsule_button(
                                                        ui,
                                                        palette,
                                                        "OPEN AI SETTINGS",
                                                        true,
                                                    )
                                                    .clicked()
                                                {
                                                    cmds.push(LauncherUiCommand::OpenSettingsTab(
                                                        SettingsTab::Ai,
                                                    ));
                                                }
                                                if turn.web_search_failed {
                                                    ui.add_space(6.0);
                                                    if render_capsule_button(
                                                        ui, palette, "RETRY", true,
                                                    )
                                                    .clicked()
                                                    {
                                                        cmds.push(
                                                            LauncherUiCommand::SubmitAiPrompt {
                                                                prompt: turn.question.clone(),
                                                                web_search: true,
                                                            },
                                                        );
                                                    }
                                                    ui.add_space(6.0);
                                                    if render_capsule_button(
                                                        ui,
                                                        palette,
                                                        "ASK WITHOUT WEB",
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        cmds.push(
                                                            LauncherUiCommand::ToggleAiWebSearch(
                                                                false,
                                                            ),
                                                        );
                                                        cmds.push(
                                                            LauncherUiCommand::SubmitAiPrompt {
                                                                prompt: turn.question.clone(),
                                                                web_search: false,
                                                            },
                                                        );
                                                    }
                                                }
                                            });
                                        });
                                    ui.add_space(8.0);
                                }

                                if !turn.answer.is_empty() {
                                    if let Some(md_act) =
                                        render_markdown(ui, palette, &turn.answer, content_w)
                                    {
                                        match md_act {
                                            MarkdownAction::OpenUrl(url) => {
                                                cmds.push(LauncherUiCommand::OpenUrl(url));
                                            }
                                            MarkdownAction::CopyCode(code) => {
                                                cmds.push(LauncherUiCommand::CopyText(code));
                                            }
                                        }
                                    }
                                    if turn.is_streaming {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("Streaming...")
                                                .font(FontId::new(10.5, mono_family()))
                                                .color(palette.accent_ink),
                                        );
                                    }
                                }

                                if state.show_ai_citations && !turn.citations.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("SOURCES")
                                            .font(FontId::new(10.0, broad_sans_family()))
                                            .color(palette.ink_muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(content_w, 0.0),
                                        Layout::left_to_right(Align::Center).with_main_wrap(true),
                                        |ui| {
                                            ui.set_max_width(content_w);
                                            for c in &turn.citations {
                                                let label = format!(
                                                    "[{}] {}",
                                                    c.index,
                                                    truncate_middle(&c.domain, 26)
                                                );
                                                if render_capsule_button(ui, palette, &label, false)
                                                    .on_hover_text(format!(
                                                        "{}\n{}",
                                                        c.title, c.url
                                                    ))
                                                    .clicked()
                                                {
                                                    cmds.push(LauncherUiCommand::OpenUrl(
                                                        c.url.clone(),
                                                    ));
                                                }
                                            }
                                        },
                                    );
                                }

                                if idx + 1 < total_turns {
                                    ui.add_space(14.0);
                                    draw_hairline(ui, palette.rule);
                                    ui.add_space(14.0);
                                }
                            }
                        });
                });
        },
    );
}

fn render_ai_empty_state(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
    content_w: f32,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    ui.add_space(6.0);
    ui.allocate_ui_with_layout(
        Vec2::new(content_w, 0.0),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            ui.label(
                RichText::new("Ask AQIRO anything.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Press Enter to ask your selected AI provider. Toggle \"Search the web\" above to ground answers with live SerpAPI citations.",
                    )
                    .font(FontId::new(12.0, mono_family()))
                    .color(palette.ink_muted),
                )
                .wrap(),
            );

            // Missing credential callouts
            let box_w = (content_w - 24.0).max(200.0);
            if state.ai_provider == AiProviderKind::Groq && !state.groq_key_configured {
                ui.add_space(12.0);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(Stroke::new(1.0, palette.terracotta))
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(box_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Groq API key is not configured yet.")
                                    .font(FontId::new(12.0, mono_medium_family()))
                                    .color(palette.ink),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if render_capsule_button(ui, palette, "CONFIGURE AI", true)
                                    .clicked()
                                {
                                    cmds.push(LauncherUiCommand::OpenSettingsTab(SettingsTab::Ai));
                                }
                            });
                        });
                    });
            }
            if state.ai_web_search && !state.serpapi_key_configured {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(Stroke::new(1.0, palette.terracotta))
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(box_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("SerpAPI key required for \"Search the web\".")
                                    .font(FontId::new(12.0, mono_medium_family()))
                                    .color(palette.ink),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if render_capsule_button(ui, palette, "ADD SERPAPI KEY", true)
                                    .clicked()
                                {
                                    cmds.push(LauncherUiCommand::OpenSettingsTab(SettingsTab::Ai));
                                }
                            });
                        });
                    });
            }

            ui.add_space(16.0);
            ui.label(
                RichText::new("EXAMPLE PROMPTS")
                    .font(FontId::new(10.0, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);
            for example in [
                "Explain how Rust ownership works with an example.",
                "Find the latest Rust GUI frameworks and compare their performance.",
            ] {
                if render_capsule_button(ui, palette, example, false).clicked() {
                    *state.query = example.to_string();
                    *state.request_focus_input = true;
                }
                ui.add_space(6.0);
            }
        },
    );
}

fn handle_keyboard_navigation(
    ctx: &egui::Context,
    state: &mut LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) -> bool {
    // Focused-only mode switching shortcuts (never globally captured)
    if shortcut_matches_input(ctx, state.next_mode_shortcut) {
        cmds.push(LauncherUiCommand::ModeSelected(state.active_mode.next()));
        return false;
    }
    if shortcut_matches_input(ctx, state.prev_mode_shortcut) {
        cmds.push(LauncherUiCommand::ModeSelected(state.active_mode.prev()));
        return false;
    }
    if shortcut_matches_input(ctx, state.intelli_shortcut) {
        cmds.push(LauncherUiCommand::ToggleIntelliSearch(
            !state.intelli_search_enabled,
        ));
        return false;
    }

    let mut down = false;
    let mut up = false;
    let mut page_down = false;
    let mut page_up = false;
    let mut activate = false;
    let mut admin_activate = false;
    let mut toggle_actions = false;
    let mut tab_next = false;
    let mut tab_prev = false;
    let mut open_settings = false;
    let mut reveal_selected = false;
    let mut copy_selected = false;
    let mut delete_selected = false;

    ctx.input(|i| {
        down = i.key_pressed(Key::ArrowDown);
        up = i.key_pressed(Key::ArrowUp);
        page_down = i.key_pressed(Key::PageDown);
        page_up = i.key_pressed(Key::PageUp);
        activate = i.key_pressed(Key::Enter) && !i.modifiers.ctrl && !i.modifiers.shift;
        admin_activate = i.key_pressed(Key::Enter) && i.modifiers.ctrl && i.modifiers.shift;
        toggle_actions = i.key_pressed(Key::K) && i.modifiers.ctrl;
        tab_next = i.key_pressed(Key::Tab) && !i.modifiers.shift;
        tab_prev = i.key_pressed(Key::Tab) && i.modifiers.shift;
        open_settings = i.key_pressed(Key::Comma) && i.modifiers.ctrl;
        reveal_selected = i.key_pressed(Key::R) && i.modifiers.ctrl;
        copy_selected = i.key_pressed(Key::C) && i.modifiers.ctrl && !i.modifiers.shift;
        delete_selected = i.key_pressed(Key::Delete) && i.modifiers.ctrl;
    });

    if open_settings {
        cmds.push(LauncherUiCommand::OpenSettings);
        return false;
    }

    match state.active_mode {
        SearchMode::SearchEngine => {
            if activate {
                let q = state.query.trim().to_string();
                if !q.is_empty() {
                    cmds.push(LauncherUiCommand::SubmitWebSearch {
                        engine: state.active_engine,
                        query: q,
                    });
                }
            }
            return false;
        }
        SearchMode::Ai => {
            if activate {
                let prompt = state.query.trim().to_string();
                if !prompt.is_empty() {
                    cmds.push(LauncherUiCommand::SubmitAiPrompt {
                        prompt,
                        web_search: state.ai_web_search,
                    });
                }
            }
            return false;
        }
        SearchMode::Clipboard => {
            let visible = filter_clipboard_indices(
                state.clipboard.entries,
                *state.clipboard.filter,
                state.query,
            );
            if !visible.is_empty() {
                if down {
                    *state.clipboard.selected_index =
                        (*state.clipboard.selected_index + 1) % visible.len();
                }
                if up {
                    *state.clipboard.selected_index =
                        (*state.clipboard.selected_index + visible.len() - 1) % visible.len();
                }
                let clamped = (*state.clipboard.selected_index).min(visible.len() - 1);
                if let Some(&entry_idx) = visible.get(clamped)
                    && let Some(entry) = state.clipboard.entries.get(entry_idx)
                {
                    if activate {
                        cmds.push(LauncherUiCommand::ClipboardPasteItem(entry.id));
                    } else if delete_selected {
                        cmds.push(LauncherUiCommand::ClipboardDeleteItem(entry.id));
                    }
                }
            }
            return false;
        }
        SearchMode::Default => {}
    }

    if tab_next || tab_prev {
        let cur = TABS
            .iter()
            .position(|(t, _)| *t == state.active_tab)
            .unwrap_or(0);
        let next = if tab_next {
            (cur + 1) % TABS.len()
        } else {
            (cur + TABS.len() - 1) % TABS.len()
        };
        cmds.push(LauncherUiCommand::CategorySelected(TABS[next].0));
    }

    if toggle_actions {
        *state.show_actions_drawer = !*state.show_actions_drawer;
    }

    let mut scrolled = false;
    if !state.results.is_empty() {
        if down {
            *state.selected_index = (*state.selected_index + 1) % state.results.len();
            scrolled = true;
        }
        if up {
            *state.selected_index =
                (*state.selected_index + state.results.len() - 1) % state.results.len();
            scrolled = true;
        }
        if page_down {
            *state.selected_index = (*state.selected_index + 8).min(state.results.len() - 1);
            scrolled = true;
        }
        if page_up {
            *state.selected_index = state.selected_index.saturating_sub(8);
            scrolled = true;
        }
        if let Some(item) = state.results.get(*state.selected_index).cloned() {
            let chosen_action = if admin_activate {
                item.actions
                    .iter()
                    .find(|a| a.id == "launch_admin")
                    .cloned()
            } else if activate {
                item.primary_action().cloned()
            } else if reveal_selected {
                item.actions.iter().find(|a| a.id == "reveal").cloned()
            } else if copy_selected {
                item.actions.iter().find(|a| a.id == "copy_path").cloned()
            } else if delete_selected {
                item.actions.iter().find(|a| a.id == "delete").cloned()
            } else {
                None
            };
            if let Some(action) = chosen_action {
                cmds.push(LauncherUiCommand::TriggerAction {
                    result: Box::new(item),
                    action: Box::new(action),
                });
            }
        }
    }
    scrolled
}

pub fn shortcut_matches_input(ctx: &egui::Context, spec: &str) -> bool {
    let Some((req_ctrl, req_alt, req_shift, req_cmd, req_key)) = parse_egui_shortcut(spec) else {
        return false;
    };
    ctx.input_mut(|i| {
        let matched = i.events.iter().any(|ev| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = ev
            else {
                return false;
            };
            if *key != req_key {
                return false;
            }
            let has_cmd = modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl);
            modifiers.ctrl == req_ctrl
                && modifiers.alt == req_alt
                && modifiers.shift == req_shift
                && has_cmd == req_cmd
        });
        if matched {
            let mods = egui::Modifiers {
                alt: req_alt,
                ctrl: req_ctrl,
                shift: req_shift,
                mac_cmd: req_cmd,
                command: req_ctrl || req_cmd,
            };
            i.consume_key(mods, req_key);
        }
        matched
    })
}

fn parse_egui_shortcut(spec: &str) -> Option<(bool, bool, bool, bool, Key)> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut cmd = false;
    let mut key_out = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "super" | "meta" | "win" | "cmd" => cmd = true,
            k => key_out = token_to_egui_key(k),
        }
    }
    key_out.map(|k| (ctrl, alt, shift, cmd, k))
}

fn token_to_egui_key(k: &str) -> Option<Key> {
    Some(match k {
        "left" | "arrowleft" => Key::ArrowLeft,
        "right" | "arrowright" => Key::ArrowRight,
        "up" | "arrowup" => Key::ArrowUp,
        "down" | "arrowdown" => Key::ArrowDown,
        "space" => Key::Space,
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "a" => Key::A,
        "b" => Key::B,
        "c" => Key::C,
        "d" => Key::D,
        "e" => Key::E,
        "f" => Key::F,
        "g" => Key::G,
        "h" => Key::H,
        "i" => Key::I,
        "j" => Key::J,
        "k" => Key::K,
        "l" => Key::L,
        "m" => Key::M,
        "n" => Key::N,
        "o" => Key::O,
        "p" => Key::P,
        "q" => Key::Q,
        "r" => Key::R,
        "s" => Key::S,
        "t" => Key::T,
        "u" => Key::U,
        "v" => Key::V,
        "w" => Key::W,
        "x" => Key::X,
        "y" => Key::Y,
        "z" => Key::Z,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => return None,
    })
}

#[derive(PartialEq, Eq)]
enum RowClick {
    None,
    Select,
    Activate,
}

#[allow(clippy::too_many_arguments)]
fn render_result_row(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    idx: usize,
    item: &SearchResult,
    is_selected: bool,
    row_height: f32,
    icon_size: f32,
    density: LayoutDensity,
    app_icons: &HashMap<String, TextureHandle>,
    scroll_to_me: bool,
) -> RowClick {
    let h = if density == LayoutDensity::Compact {
        (row_height - 12.0).clamp(32.0, 56.0)
    } else {
        row_height.clamp(38.0, 68.0)
    };
    let w = ui.available_width().max(200.0);

    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    if scroll_to_me {
        ui.scroll_to_rect(row_rect, None);
    }

    let (bg, title_col, sub_col, num_col, match_col, selected_bar) = if is_selected {
        (
            to_color32_opaque(palette.tokens.result.selected),
            to_color32_opaque(palette.tokens.result.title),
            to_color32_opaque(palette.tokens.result.description),
            palette.accent_ink,
            palette.accent_ink,
            true,
        )
    } else if resp.hovered() {
        (
            to_color32(palette.tokens.result.hover),
            to_color32_opaque(palette.tokens.result.title),
            to_color32_opaque(palette.tokens.result.description),
            palette.ink,
            palette.accent_ink,
            false,
        )
    } else {
        (
            Color32::TRANSPARENT,
            to_color32_opaque(palette.tokens.result.title),
            to_color32_opaque(palette.tokens.result.description),
            palette.ink_muted,
            palette.accent_ink,
            false,
        )
    };

    let row_rounding =
        CornerRadius::same((palette.tokens.effect.corner_radius * 0.5).clamp(0.0, 8.0) as u8);
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(row_rect, row_rounding, bg);
    }
    if selected_bar {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(row_rect.min, Vec2::new(3.5, row_rect.height())),
            CornerRadius::ZERO,
            to_color32_opaque(palette.tokens.accent.primary),
        );
    }

    let marker = format!("{:02}", idx + 1);
    ui.painter().text(
        egui::pos2(row_rect.left() + 18.0, row_rect.center().y),
        egui::Align2::LEFT_CENTER,
        marker,
        FontId::new(11.5, broad_sans_family()),
        num_col,
    );

    let icon_side = icon_size.clamp(18.0, 32.0);
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(
            row_rect.left() + 50.0 + icon_side * 0.5,
            row_rect.center().y,
        ),
        Vec2::splat(icon_side),
    );
    paint_result_icon(
        ui.painter(),
        icon_rect,
        item,
        is_selected,
        palette,
        app_icons,
    );

    let primary_intelli_badge = item
        .intelli_info
        .as_ref()
        .and_then(|info| info.badges.first())
        .map(String::as_str);

    let text_left = icon_rect.right() + 12.0;
    let badge_reserve = if primary_intelli_badge.is_some() {
        118.0
    } else {
        64.0
    };
    let right_limit = row_rect.right() - badge_reserve;
    let clip_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.top()),
        egui::pos2(right_limit, row_rect.bottom()),
    );

    let title_size = 18.0;
    let title_job = build_highlighted_job(
        &item.title,
        &item.title_match_indices,
        title_size,
        title_col,
        match_col,
    );
    let title_galley = ui.painter().layout_job(title_job);
    let title_y = if density == LayoutDensity::Compact {
        row_rect.center().y - title_galley.size().y * 0.5
    } else {
        row_rect.top() + 7.0
    };
    ui.painter().with_clip_rect(clip_rect).galley(
        egui::pos2(text_left, title_y),
        title_galley,
        title_col,
    );

    if density == LayoutDensity::Expanded {
        let sub_size = 11.0;
        let sub_galley = ui.painter().layout_no_wrap(
            truncate_middle(&item.description, 64),
            FontId::new(sub_size, mono_family()),
            sub_col,
        );
        ui.painter().with_clip_rect(clip_rect).galley(
            egui::pos2(text_left, row_rect.bottom() - sub_galley.size().y - 6.0),
            sub_galley,
            sub_col,
        );
    }

    if is_selected {
        if let Some(badge) = primary_intelli_badge {
            ui.painter().text(
                egui::pos2(row_rect.right() - 44.0, row_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                badge,
                FontId::new(10.5, mono_medium_family()),
                palette.accent_ink,
            );
        }
        paint_northeast_arrow(
            ui.painter(),
            egui::pos2(row_rect.right() - 26.0, row_rect.center().y),
            12.0,
            to_color32_opaque(palette.tokens.accent.primary),
        );
    } else if let Some(badge) = primary_intelli_badge {
        ui.painter().text(
            egui::pos2(row_rect.right() - 20.0, row_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            badge,
            FontId::new(10.5, mono_medium_family()),
            palette.accent_ink,
        );
    } else {
        ui.painter().text(
            egui::pos2(row_rect.right() - 20.0, row_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            item.category.badge(),
            FontId::new(10.0, broad_sans_family()),
            palette.ink_muted,
        );
    }

    ui.painter().line_segment(
        [
            egui::pos2(row_rect.left(), row_rect.bottom()),
            egui::pos2(row_rect.right(), row_rect.bottom()),
        ],
        palette.hairline_stroke(),
    );

    if resp.double_clicked() || (resp.clicked() && is_selected) {
        RowClick::Activate
    } else if resp.clicked() {
        RowClick::Select
    } else {
        RowClick::None
    }
}

fn render_preview_and_actions(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    item: &SearchResult,
    state: &mut LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    egui::ScrollArea::vertical()
        .id_salt("preview_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 20.0).max(160.0));
                    ui.label(
                        RichText::new(item.category.label().to_ascii_uppercase())
                            .font(FontId::new(11.0, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(4.0);
                    let preview_tex = match &item.icon {
                        IconHint::App { path: Some(p) } => {
                            let key = p.to_string_lossy();
                            state.app_icons.get(key.as_ref())
                        }
                        _ => None,
                    };
                    if let Some(tex) = preview_tex {
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                            ui.painter().image(
                                tex.id(),
                                icon_rect,
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.add_space(10.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&item.title)
                                        .font(FontId::new(28.0, serif_family()))
                                        .color(palette.ink),
                                )
                                .wrap(),
                            );
                        });
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&item.title)
                                    .font(FontId::new(28.0, serif_family()))
                                    .color(palette.ink),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&item.uri_or_payload)
                                .font(FontId::new(11.5, mono_family()))
                                .color(palette.ink_muted),
                        )
                        .wrap(),
                    );
                });
            });

            ui.add_space(12.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(10.0);

            if let Some(info) = &item.preview {
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 20.0).max(160.0));
                        let kind = if info.is_dir {
                            "Folder".to_string()
                        } else {
                            info.extension
                                .as_deref()
                                .map(|e| format!("{} file", e.to_ascii_uppercase()))
                                .unwrap_or_else(|| "File".to_string())
                        };
                        let modified = Local
                            .timestamp_opt(info.modified_epoch_secs, 0)
                            .single()
                            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                            .unwrap_or_else(|| "Unknown".to_string());

                        let loc_ref = item
                            .intelli_info
                            .as_ref()
                            .and_then(|i| {
                                i.page_number
                                    .map(|p| format!("   Page {p}"))
                                    .or_else(|| i.line_number.map(|l| format!("   Line {l}")))
                            })
                            .unwrap_or_default();

                        ui.label(
                            RichText::new(format!(
                                "{kind}   {}   Modified {modified}{loc_ref}",
                                if info.is_dir {
                                    "Directory".to_string()
                                } else {
                                    format_bytes(info.size_bytes)
                                }
                            ))
                            .font(FontId::new(11.5, mono_family()))
                            .color(palette.ink),
                        );

                        if let Some(intelli) = &item.intelli_info
                            && !intelli.badges.is_empty()
                        {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for badge in &intelli.badges {
                                    egui::Frame::new()
                                        .fill(palette.capsule_alt_bg)
                                        .stroke(palette.hairline_stroke())
                                        .corner_radius(palette.capsule_radius)
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(badge)
                                                    .font(FontId::new(10.5, mono_medium_family()))
                                                    .color(palette.accent_ink),
                                            );
                                        });
                                }
                            });
                        }

                        if !info.is_dir
                            && (is_text_previewable(info.extension.as_deref())
                                || item.category == ResultCategory::Image)
                        {
                            let path_key = info.path.display().to_string();
                            if state.preview_cache_path.as_deref() != Some(path_key.as_str()) {
                                *state.preview_cache_path = Some(path_key.clone());
                                *state.preview_cache_text =
                                    if is_text_previewable(info.extension.as_deref()) {
                                        read_text_preview(&info.path)
                                    } else {
                                        None
                                    };
                                *state.preview_cache_image = if item.category
                                    == ResultCategory::Image
                                {
                                    load_image_thumbnail_texture(ui.ctx(), &info.path, &path_key)
                                } else {
                                    None
                                };
                            }
                        }

                        if item.category == ResultCategory::Image
                            && let Some(tex) = state.preview_cache_image.as_ref()
                        {
                            ui.add_space(8.0);
                            let avail = (ui.available_width() - 24.0).clamp(120.0, 280.0);
                            let raw = tex.size_vec2();
                            let scale = (avail / raw.x.max(1.0))
                                .min(140.0 / raw.y.max(1.0))
                                .min(1.0);
                            ui.add(egui::Image::new((tex.id(), raw * scale)));
                        }

                        if let Some(intelli) = &item.intelli_info {
                            let body = intelli
                                .extracted_preview
                                .as_deref()
                                .unwrap_or(intelli.snippet.as_str());
                            if !body.is_empty() {
                                ui.add_space(8.0);
                                egui::Frame::new()
                                    .fill(palette.canvas)
                                    .stroke(palette.hairline_stroke())
                                    .corner_radius(CornerRadius::ZERO)
                                    .inner_margin(10.0)
                                    .show(ui, |ui| {
                                        ui.set_max_width((ui.available_width() - 20.0).max(140.0));
                                        ui.label(
                                            RichText::new(body)
                                                .font(FontId::new(11.0, mono_family()))
                                                .color(palette.ink),
                                        );
                                    });
                            }
                        } else if !info.is_dir
                            && is_text_previewable(info.extension.as_deref())
                            && let Some(snippet) = state.preview_cache_text.as_deref()
                        {
                            ui.add_space(10.0);
                            egui::Frame::new()
                                .fill(palette.canvas)
                                .stroke(palette.hairline_stroke())
                                .corner_radius(CornerRadius::ZERO)
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    ui.set_max_width((ui.available_width() - 20.0).max(140.0));
                                    ui.label(
                                        RichText::new(snippet)
                                            .font(FontId::new(11.0, mono_family()))
                                            .color(palette.ink),
                                    );
                                });
                        }
                    });
                });
                ui.add_space(12.0);
                draw_hairline(ui, palette.rule);
                ui.add_space(10.0);
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    ui.label(
                        RichText::new(&item.description)
                            .font(FontId::new(12.0, mono_family()))
                            .color(palette.ink_muted),
                    );
                });
                ui.add_space(12.0);
                draw_hairline(ui, palette.rule);
                ui.add_space(10.0);
            }

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if *state.show_actions_drawer {
                        "ACTIONS (CTRL+K)"
                    } else {
                        "ACTIONS"
                    })
                    .font(FontId::new(11.0, broad_sans_family()))
                    .color(palette.ink_muted),
                );
            });
            ui.add_space(8.0);

            let action_gap = 6.0;
            // Keep the action column on the same inset as the detail content.
            // Previously only the button width was reduced; the buttons still
            // started at the panel edge, making the column visibly off-center.
            let action_width = (ui.available_width() - 48.0).max(120.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, action_gap);
                    for (idx, action) in item.actions.iter().enumerate() {
                        let is_primary = idx == 0;
                        let fill = if is_primary {
                            palette.capsule_bg
                        } else {
                            palette.capsule_alt_bg
                        };
                        let text_col = if action.is_destructive {
                            palette.danger
                        } else if is_primary {
                            palette.capsule_ink
                        } else {
                            palette.capsule_alt_ink
                        };
                        let stroke = if action.is_destructive {
                            Stroke::new(1.0, palette.danger)
                        } else if is_primary {
                            Stroke::NONE
                        } else {
                            palette.hairline_stroke()
                        };

                        let label = match &action.shortcut_hint {
                            Some(h) => format!("{}  ({})", action.label.to_ascii_uppercase(), h),
                            None => action.label.to_ascii_uppercase(),
                        };
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .font(FontId::new(11.0, mono_medium_family()))
                                .color(text_col),
                        )
                        .wrap()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(palette.capsule_radius)
                        .min_size(Vec2::new(action_width, 42.0));

                        if ui.add_sized(Vec2::new(action_width, 42.0), btn).clicked() {
                            cmds.push(LauncherUiCommand::TriggerAction {
                                result: Box::new(item.clone()),
                                action: Box::new(action.clone()),
                            });
                        }
                    }
                });
            });
            ui.add_space(12.0);
        });
}

fn render_empty_state(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    ui.add_space(40.0);
    ui.horizontal(|ui| {
        ui.add_space(32.0);
        ui.vertical(|ui| {
            if state.query.trim().is_empty() {
                ui.label(
                    RichText::new("Everything,")
                        .font(FontId::new(40.0, serif_family()))
                        .color(palette.ink),
                );
                ui.label(
                    RichText::new("one search away.")
                        .font(FontId::new(40.0, serif_italic_family()))
                        .color(palette.ink),
                );
                ui.add_space(12.0);
                ui.label(
                    RichText::new(
                        "Type an application name, filename, or boolean expression such as (report OR summary) AND ext:pdf.",
                    )
                    .font(FontId::new(12.5, mono_family()))
                    .color(palette.ink_muted),
                );
                ui.add_space(20.0);
                ui.horizontal_wrapped(|ui| {
                    let examples = [
                        "app:code",
                        "ext:pdf",
                        "modified:today",
                        "size:>1mb",
                        "type:image",
                    ];
                    for ex in examples {
                        if render_capsule_button(ui, palette, &ex.to_ascii_uppercase(), false)
                            .clicked()
                        {
                            *state.query = ex.to_string();
                            cmds.push(LauncherUiCommand::QueryChanged);
                        }
                    }
                });
                ui.add_space(18.0);
                if render_capsule_button(ui, palette, "REBUILD INDEX", true).clicked() {
                    cmds.push(LauncherUiCommand::RebuildIndex);
                }
            } else {
                ui.label(
                    RichText::new("No matching entries")
                        .font(FontId::new(34.0, serif_family()))
                        .color(palette.ink),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Check spelling, switch view tabs, or add indexed directories in Settings.",
                    )
                    .font(FontId::new(12.5, mono_family()))
                    .color(palette.ink_muted),
                );
            }
        });
    });
}

fn render_capsule_button(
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
    let btn = egui::Button::new(
        RichText::new(label)
            .font(FontId::new(11.0, mono_medium_family()))
            .color(text_col),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(palette.capsule_radius)
    .min_size(Vec2::new(72.0, 30.0));
    ui.add(btn)
}

fn render_close_button(ui: &mut egui::Ui, palette: &ThemePalette) -> egui::Response {
    render_panel_icon_button(
        ui,
        palette,
        28.0,
        "Close launcher",
        "Close (Esc)",
        palette.danger,
        |painter, center, stroke| paint_close_glyph(painter, center, 4.5, stroke),
    )
}

fn render_panel_icon_button(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    size: f32,
    accessible_label: &str,
    tooltip: &str,
    hover_fg: Color32,
    paint_glyph: impl FnOnce(&egui::Painter, egui::Pos2, Stroke),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::Button,
            ui.is_enabled(),
            accessible_label,
        )
    });
    let fill = if resp.hovered() {
        palette.canvas_hover
    } else {
        palette.capsule_alt_bg
    };
    let fg = if resp.hovered() {
        hover_fg
    } else {
        palette.ink
    };
    ui.painter().rect(
        rect,
        palette.capsule_radius,
        fill,
        palette.hairline_stroke(),
        egui::StrokeKind::Inside,
    );
    paint_glyph(ui.painter(), rect.center(), Stroke::new(1.5, fg));
    resp.on_hover_text(tooltip)
}

fn paint_close_glyph(painter: &egui::Painter, c: egui::Pos2, r: f32, stroke: Stroke) {
    painter.line_segment(
        [egui::pos2(c.x - r, c.y - r), egui::pos2(c.x + r, c.y + r)],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(c.x + r, c.y - r), egui::pos2(c.x - r, c.y + r)],
        stroke,
    );
}

fn paint_refresh_glyph(painter: &egui::Painter, c: egui::Pos2, r: f32, stroke: Stroke) {
    let steps = 14usize;
    let start_angle = -0.35_f32 * std::f32::consts::PI;
    let end_angle = 1.25_f32 * std::f32::consts::PI;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_angle + (end_angle - start_angle) * t;
        pts.push(egui::pos2(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(egui::Shape::line(pts, stroke));
    let tip = egui::pos2(c.x + r * start_angle.cos(), c.y + r * start_angle.sin());
    let head = 2.6_f32;
    painter.line_segment([tip, egui::pos2(tip.x - head, tip.y - 0.8)], stroke);
    painter.line_segment([tip, egui::pos2(tip.x - 0.5, tip.y - head)], stroke);
}

fn paint_ai_spark_mark(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let c = rect.center();
    let r = size * 0.42;
    let stroke = Stroke::new(1.5, color);
    ui.painter()
        .line_segment([egui::pos2(c.x, c.y - r), egui::pos2(c.x, c.y + r)], stroke);
    ui.painter()
        .line_segment([egui::pos2(c.x - r, c.y), egui::pos2(c.x + r, c.y)], stroke);
    let d = r * 0.55;
    ui.painter().line_segment(
        [egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)],
        stroke,
    );
    ui.painter().line_segment(
        [egui::pos2(c.x + d, c.y - d), egui::pos2(c.x - d, c.y + d)],
        stroke,
    );
}

fn paint_clipboard_mark(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let stroke = Stroke::new(1.4, color);
    let board = rect.shrink2(Vec2::new(2.5, 1.5));
    ui.painter().rect_stroke(
        board,
        CornerRadius::same(2),
        stroke,
        egui::StrokeKind::Inside,
    );
    let clip = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, board.top()),
        Vec2::new(size * 0.42, 3.5),
    );
    ui.painter().rect_filled(clip, CornerRadius::same(1), color);
}

fn paint_result_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    item: &SearchResult,
    is_selected: bool,
    palette: &ThemePalette,
    app_icons: &HashMap<String, TextureHandle>,
) {
    if let IconHint::App { path: Some(p) } = &item.icon {
        let key = p.to_string_lossy();
        if let Some(tex) = app_icons.get(key.as_ref()) {
            painter.image(
                tex.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            return;
        }
    }

    let fg = if is_selected {
        palette.capsule_ink
    } else {
        palette.ink_muted
    };
    let stroke = Stroke::new(1.3, fg);
    match &item.icon {
        IconHint::Folder => {
            let body = rect.shrink2(Vec2::new(2.0, 4.0));
            painter.rect_stroke(
                body,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            let tab_y = body.top() - 2.5;
            painter.line_segment(
                [
                    egui::pos2(body.left() + 1.0, tab_y),
                    egui::pos2(body.left() + body.width() * 0.45, tab_y),
                ],
                stroke,
            );
        }
        IconHint::File { .. } => {
            let doc = rect.shrink2(Vec2::new(4.0, 2.0));
            painter.rect_stroke(doc, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            let y1 = doc.top() + doc.height() * 0.38;
            let y2 = doc.top() + doc.height() * 0.64;
            painter.line_segment(
                [
                    egui::pos2(doc.left() + 3.0, y1),
                    egui::pos2(doc.right() - 3.0, y1),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(doc.left() + 3.0, y2),
                    egui::pos2(doc.right() - 5.0, y2),
                ],
                stroke,
            );
        }
        _ => {
            let badge = rect.shrink(1.5);
            painter.rect_stroke(
                badge,
                CornerRadius::same(5),
                stroke,
                egui::StrokeKind::Inside,
            );
            let initial = item
                .title
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "A".to_string());
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                FontId::new(11.0, broad_sans_family()),
                fg,
            );
        }
    }
}

fn paint_northeast_arrow(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    let half = size * 0.5;
    let bl = egui::pos2(center.x - half, center.y + half);
    let tr = egui::pos2(center.x + half, center.y - half);
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([bl, tr], stroke);
    painter.line_segment([tr, egui::pos2(tr.x - size * 0.55, tr.y)], stroke);
    painter.line_segment([tr, egui::pos2(tr.x, tr.y + size * 0.55)], stroke);
}

fn build_highlighted_job(
    text: &str,
    match_indices: &[usize],
    font_size: f32,
    normal_color: Color32,
    match_color: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let highlights: HashSet<usize> = match_indices.iter().copied().collect();
    let normal_fmt = TextFormat {
        font_id: FontId::new(font_size, serif_family()),
        color: normal_color,
        ..Default::default()
    };
    let match_fmt = TextFormat {
        font_id: FontId::new(font_size, serif_italic_family()),
        color: match_color,
        underline: Stroke::new(1.0, match_color),
        ..Default::default()
    };

    let mut buf = String::new();
    let mut current_match = None;

    for (idx, ch) in text.chars().enumerate() {
        let is_match = highlights.contains(&idx);
        if current_match == Some(is_match) {
            buf.push(ch);
        } else {
            if !buf.is_empty() {
                job.append(
                    &buf,
                    0.0,
                    if current_match == Some(true) {
                        match_fmt.clone()
                    } else {
                        normal_fmt.clone()
                    },
                );
                buf.clear();
            }
            current_match = Some(is_match);
            buf.push(ch);
        }
    }
    if !buf.is_empty() {
        job.append(
            &buf,
            0.0,
            if current_match == Some(true) {
                match_fmt
            } else {
                normal_fmt
            },
        );
    }
    job
}

fn paint_search_mark(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let c = rect.center() - Vec2::splat(1.5);
    let r = size * 0.30;
    ui.painter().circle_stroke(c, r, Stroke::new(1.5, color));
    let handle_start = c + Vec2::splat(r * 0.72);
    let handle_end = rect.right_bottom() - Vec2::splat(2.0);
    ui.painter()
        .line_segment([handle_start, handle_end], Stroke::new(1.5, color));
}

fn draw_hairline(ui: &mut egui::Ui, color: Color32) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [rect.left_top(), egui::pos2(rect.right(), rect.top())],
        Stroke::new(1.0, color),
    );
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 10 {
        return s.to_string();
    }
    let keep = (max_chars - 3) / 2;
    let start: String = s.chars().take(keep).collect();
    let end: String = s.chars().skip(count - keep).collect();
    format!("{start}...{end}")
}

fn is_text_previewable(ext: Option<&str>) -> bool {
    let Some(ext) = ext else { return false };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "rs"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "py"
            | "js"
            | "ts"
            | "csv"
            | "log"
            | "sh"
            | "ps1"
    )
}

fn read_text_preview(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 128 * 1024 {
        return Some("[File larger than 128 KB; press Enter to open]".to_string());
    }
    let raw = std::fs::read_to_string(path).ok()?;
    let preview: String = raw.lines().take(12).collect::<Vec<_>>().join("\n");
    if preview.is_empty() {
        None
    } else {
        Some(preview)
    }
}

fn compute_cover_uv(image_size: Vec2, container_size: Vec2) -> egui::Rect {
    let img_aspect = (image_size.x / image_size.y.max(1.0)).max(0.01);
    let box_aspect = (container_size.x / container_size.y.max(1.0)).max(0.01);
    let (u_span, v_span) = if box_aspect > img_aspect {
        (1.0, img_aspect / box_aspect)
    } else {
        (box_aspect / img_aspect, 1.0)
    };
    let u_min = (1.0 - u_span) * 0.5;
    let v_min = (1.0 - v_span) * 0.5;
    egui::Rect::from_min_max(
        egui::Pos2::new(u_min, v_min),
        egui::Pos2::new(u_min + u_span, v_min + v_span),
    )
}

fn load_image_thumbnail_texture(
    ctx: &egui::Context,
    path: &Path,
    cache_key: &str,
) -> Option<TextureHandle> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 20 * 1024 * 1024 {
        return None;
    }
    let reader = image::ImageReader::open(path).ok()?;
    let dims = reader.into_dimensions().ok()?;
    if dims.0 == 0 || dims.1 == 0 || dims.0 > 8192 || dims.1 > 8192 {
        return None;
    }
    let img = image::open(path).ok()?;
    let thumb = img.resize(320, 200, FilterType::Triangle).to_rgba8();
    let size = [thumb.width() as usize, thumb.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
    Some(ctx.load_texture(
        format!("intelli_preview:{cache_key}"),
        color,
        TextureOptions::LINEAR,
    ))
}
