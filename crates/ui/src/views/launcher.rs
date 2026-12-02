use crate::fonts::{
    broad_sans_family, mono_family, mono_medium_family, serif_family, serif_italic_family,
};
use crate::theme::ThemePalette;
use aqiro_core::{CategoryFilter, IconHint, LayoutDensity, ResultAction, SearchResult};
use aqiro_providers::files::format_bytes;
use chrono::{Local, TimeZone};
use egui::text::LayoutJob;
use egui::{
    Align, Color32, CornerRadius, FontId, Key, Layout, Margin, RichText, Stroke, TextFormat,
    TextureHandle, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub enum LauncherUiCommand {
    QueryChanged,
    CategorySelected(CategoryFilter),
    TriggerAction {
        result: Box<SearchResult>,
        action: Box<ResultAction>,
    },
    OpenSettings,
    RebuildIndex,
    ClearQuery,
    CloseRequested,
}

pub struct LauncherViewState<'a> {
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
    pub preview_cache_path: &'a mut Option<String>,
    pub preview_cache_text: &'a mut Option<String>,
    pub app_icons: &'a HashMap<String, TextureHandle>,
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

    // Corner navigation header (DESIGN.md: compact brand mark left, settings & close controls right)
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

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            if render_close_button(ui, palette).clicked() {
                cmds.push(LauncherUiCommand::CloseRequested);
            }
            ui.add_space(8.0);
            if render_two_hairline_menu_button(ui, palette).clicked() {
                cmds.push(LauncherUiCommand::OpenSettings);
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

    // Search input row
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        paint_search_mark(ui, palette.ink, 18.0);
        ui.add_space(12.0);

        let avail = (ui.available_width() - 32.0).max(160.0);
        let edit = egui::TextEdit::singleline(state.query)
            .hint_text("Search apps, files, ext:pdf, (report OR summary)...")
            .font(FontId::new(palette.font_size + 3.0, mono_family()))
            .text_color(palette.ink)
            .frame(egui::Frame::NONE)
            .desired_width(avail);

        let resp = ui.add(edit);
        if *state.request_focus_input {
            resp.request_focus();
            *state.request_focus_input = false;
        }
        if resp.changed() {
            *state.selected_index = 0;
            cmds.push(LauncherUiCommand::QueryChanged);
        }
    });
    ui.add_space(10.0);
    draw_hairline(ui, palette.rule);

    // View toggle capsule strip & live index readout (DESIGN.md: shared 20px capsule toggle)
    if state.show_category_tabs {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            egui::Frame::new()
                .fill(palette.capsule_alt_bg)
                .stroke(palette.hairline_stroke())
                .corner_radius(palette.capsule_radius)
                .inner_margin(Margin::symmetric(3, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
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
                        .min_size(Vec2::new(56.0, 26.0));
                        if ui.add(btn).clicked() {
                            cmds.push(LauncherUiCommand::CategorySelected(tab));
                        }
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(24.0);
                let index_label = if state.is_indexing {
                    "INDEXING".to_string()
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
                ui.label(
                    RichText::new(index_label)
                        .font(FontId::new(11.0, broad_sans_family()))
                        .color(palette.ink_muted),
                );
            });
        });
        ui.add_space(10.0);
        draw_hairline(ui, palette.rule);
    }

    // Main Content Area
    let footer_h = 44.0;
    let body_height = (ui.available_height() - footer_h).max(160.0);
    if state.results.is_empty() {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), body_height),
            Layout::top_down(Align::LEFT),
            |ui| {
                render_empty_state(ui, palette, state, &mut cmds);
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
                // Left Ruled Results List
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

                // Right Ruled Preview & Actions Pane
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
                                render_preview_and_actions(
                                    ui, palette, &selected, state, &mut cmds,
                                );
                            }
                        },
                    );
                }
            },
        );
    }

    // Charcoal Closing Band (DESIGN.md: solid charcoal footer with white reversed mono utility)
    egui::Frame::new()
        .fill(palette.closing_bg)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(24, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(banner) = state.status_banner {
                    ui.label(
                        RichText::new(banner)
                            .font(FontId::new(11.5, mono_medium_family()))
                            .color(palette.closing_ink),
                    );
                } else {
                    ui.label(
                        RichText::new(
                            "UP/DOWN NAVIGATE   ENTER OPEN   CTRL+K ACTIONS   TAB FILTER   ESC HIDE",
                        )
                        .font(FontId::new(10.5, mono_family()))
                        .color(palette.closing_muted),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(state.hotkey_badge.to_ascii_uppercase())
                            .font(FontId::new(10.5, mono_medium_family()))
                            .color(palette.closing_ink),
                    );
                    if !state.results.is_empty() {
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
                    }
                });
            });
        });

    cmds
}

fn handle_keyboard_navigation(
    ctx: &egui::Context,
    state: &mut LauncherViewState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) -> bool {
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
        (row_height - 12.0).max(36.0)
    } else {
        row_height.max(48.0)
    };
    let w = ui.available_width().max(200.0);

    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    if scroll_to_me {
        ui.scroll_to_rect(row_rect, None);
    }

    // DESIGN.md Archive tile: reversal to charcoal with white text on selection
    let (bg, title_col, sub_col, num_col, match_col) = if is_selected {
        (
            palette.capsule_bg,
            palette.capsule_ink,
            palette.closing_muted,
            palette.capsule_ink,
            palette.capsule_ink,
        )
    } else if resp.hovered() {
        (
            palette.canvas_hover,
            palette.ink,
            palette.ink_muted,
            palette.ink,
            palette.accent,
        )
    } else {
        (
            Color32::TRANSPARENT,
            palette.ink,
            palette.ink_muted,
            palette.ink_muted,
            palette.accent,
        )
    };

    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(row_rect, CornerRadius::ZERO, bg);
    }

    // Broad-sans index marker (DESIGN.md process/editorial numbering)
    let marker = format!("{:02}", idx + 1);
    ui.painter().text(
        egui::pos2(row_rect.left() + 18.0, row_rect.center().y),
        egui::Align2::LEFT_CENTER,
        marker,
        FontId::new(11.5, broad_sans_family()),
        num_col,
    );

    // Application / entry icon
    let icon_side = icon_size.clamp(18.0, 28.0);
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

    let text_left = icon_rect.right() + 12.0;
    let right_limit = row_rect.right() - 48.0;
    let clip_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.top()),
        egui::pos2(right_limit, row_rect.bottom()),
    );

    // Title in Instrument Serif
    let title_size = (palette.font_size + 6.0).clamp(17.0, 24.0);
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
        let sub_galley = ui.painter().layout_no_wrap(
            truncate_middle(&item.description, 64),
            FontId::new(11.0, mono_family()),
            sub_col,
        );
        ui.painter().with_clip_rect(clip_rect).galley(
            egui::pos2(text_left, row_rect.bottom() - sub_galley.size().y - 6.0),
            sub_galley,
            sub_col,
        );
    }

    // Unboxed directional northeast arrow on selection (DESIGN.md Icons: 1.5px stroke)
    if is_selected {
        paint_northeast_arrow(
            ui.painter(),
            egui::pos2(row_rect.right() - 26.0, row_rect.center().y),
            12.0,
            palette.capsule_ink,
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

    // Bottom 1px hairline rule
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
                            ui.label(
                                RichText::new(&item.title)
                                    .font(FontId::new(28.0, serif_family()))
                                    .color(palette.ink),
                            );
                        });
                    } else {
                        ui.label(
                            RichText::new(&item.title)
                                .font(FontId::new(28.0, serif_family()))
                                .color(palette.ink),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&item.uri_or_payload)
                            .font(FontId::new(11.5, mono_family()))
                            .color(palette.ink_muted),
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

                        ui.label(
                            RichText::new(format!(
                                "{kind}   {}   Modified {modified}",
                                if info.is_dir {
                                    "Directory".to_string()
                                } else {
                                    format_bytes(info.size_bytes)
                                }
                            ))
                            .font(FontId::new(11.5, mono_family()))
                            .color(palette.ink),
                        );

                        if !info.is_dir && is_text_previewable(info.extension.as_deref()) {
                            let path_key = info.path.display().to_string();
                            if state.preview_cache_path.as_deref() != Some(path_key.as_str()) {
                                *state.preview_cache_path = Some(path_key);
                                *state.preview_cache_text = read_text_preview(&info.path);
                            }
                            if let Some(snippet) = state.preview_cache_text.as_deref() {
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

            for (idx, action) in item.actions.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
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
                    let w = (ui.available_width() - 24.0).max(140.0);
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .font(FontId::new(11.0, mono_medium_family()))
                            .color(text_col),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(palette.capsule_radius)
                    .min_size(Vec2::new(w, 34.0));

                    if ui.add(btn).clicked() {
                        cmds.push(LauncherUiCommand::TriggerAction {
                            result: Box::new(item.clone()),
                            action: Box::new(action.clone()),
                        });
                    }
                });
                ui.add_space(4.0);
            }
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
    .min_size(Vec2::new(72.0, 32.0));
    ui.add(btn)
}

fn render_close_button(ui: &mut egui::Ui, palette: &ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), egui::Sense::click());
    let fill = if resp.hovered() {
        palette.canvas_hover
    } else {
        palette.capsule_alt_bg
    };
    let fg = if resp.hovered() {
        palette.danger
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
    let r = 4.5;
    let c = rect.center();
    let stroke = Stroke::new(1.5, fg);
    ui.painter().line_segment(
        [egui::pos2(c.x - r, c.y - r), egui::pos2(c.x + r, c.y + r)],
        stroke,
    );
    ui.painter().line_segment(
        [egui::pos2(c.x + r, c.y - r), egui::pos2(c.x - r, c.y + r)],
        stroke,
    );
    resp.on_hover_text("Close (Esc)")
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

fn render_two_hairline_menu_button(ui: &mut egui::Ui, palette: &ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 24.0), egui::Sense::click());
    let color = if resp.hovered() {
        palette.accent
    } else {
        palette.ink
    };
    let y1 = rect.center().y - 3.5;
    let y2 = rect.center().y + 3.5;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 4.0, y1),
            egui::pos2(rect.right() - 4.0, y1),
        ],
        Stroke::new(1.2, color),
    );
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 4.0, y2),
            egui::pos2(rect.right() - 4.0, y2),
        ],
        Stroke::new(1.2, color),
    );
    resp.on_hover_text("Settings")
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
