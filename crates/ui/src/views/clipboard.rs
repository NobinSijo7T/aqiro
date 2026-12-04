use crate::fonts::{broad_sans_family, mono_family, mono_medium_family, serif_italic_family};
use crate::theme::ThemePalette;
use crate::views::launcher::LauncherUiCommand;
use aqiro_core::{ClipboardEntry, ClipboardEntryKind};
use chrono::Utc;
use egui::{
    Align, Color32, ColorImage, CornerRadius, FontId, Layout, Margin, RichText, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use image::imageops::FilterType;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipboardFilter {
    #[default]
    All,
    Text,
    Screenshots,
}

impl ClipboardFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Text, Self::Screenshots];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Text => "TEXT",
            Self::Screenshots => "SCREENSHOTS",
        }
    }
}

pub struct ClipboardUiState<'a> {
    pub entries: &'a [ClipboardEntry],
    pub filter: &'a mut ClipboardFilter,
    pub selected_index: &'a mut usize,
    pub ocr_busy_id: Option<i64>,
    pub ocr_last_elapsed_ms: Option<(i64, u64)>,
    pub thumbnails: &'a mut HashMap<i64, TextureHandle>,
}

pub fn filter_clipboard_indices(
    entries: &[ClipboardEntry],
    filter: ClipboardFilter,
    query: &str,
) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| match filter {
            ClipboardFilter::All => true,
            ClipboardFilter::Text => e.kind == ClipboardEntryKind::Text,
            ClipboardFilter::Screenshots => e.kind == ClipboardEntryKind::Image,
        })
        .filter(|(_, e)| {
            if q.is_empty() {
                return true;
            }
            if let Some(txt) = &e.text_content
                && txt.to_ascii_lowercase().contains(&q)
            {
                return true;
            }
            if let Some(ocr) = &e.extracted_text
                && ocr.to_ascii_lowercase().contains(&q)
            {
                return true;
            }
            if e.kind == ClipboardEntryKind::Image {
                let meta = format!("screenshot image {}x{}", e.image_width, e.image_height);
                if meta.contains(&q) {
                    return true;
                }
            }
            false
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn render_clipboard_bar_controls(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    clip: &mut ClipboardUiState<'_>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let clear_btn = egui::Button::new(
            RichText::new("CLEAR")
                .font(FontId::new(10.0, mono_medium_family()))
                .color(palette.ink_muted),
        )
        .fill(palette.capsule_alt_bg)
        .stroke(palette.hairline_stroke())
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(56.0, 24.0));
        if ui
            .add(clear_btn)
            .on_hover_text("Clear unpinned clipboard history")
            .clicked()
        {
            cmds.push(LauncherUiCommand::ClipboardClearUnpinned);
        }

        for filter in ClipboardFilter::ALL.into_iter().rev() {
            let active = *clip.filter == filter;
            let (fill, fg, stroke) = if active {
                (palette.capsule_bg, palette.capsule_ink, Stroke::NONE)
            } else {
                (
                    palette.capsule_alt_bg,
                    palette.capsule_alt_ink,
                    palette.hairline_stroke(),
                )
            };
            let btn = egui::Button::new(
                RichText::new(filter.label())
                    .font(FontId::new(10.0, mono_medium_family()))
                    .color(fg),
            )
            .fill(fill)
            .stroke(stroke)
            .corner_radius(palette.capsule_radius)
            .min_size(Vec2::new(48.0, 24.0));
            if ui.add(btn).clicked() && !active {
                cmds.push(LauncherUiCommand::ClipboardFilterSelected(filter));
            }
        }
    });
}

pub fn render_clipboard_mode_body(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    query: &str,
    clip: &mut ClipboardUiState<'_>,
    body_height: f32,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    let visible_indices = filter_clipboard_indices(clip.entries, *clip.filter, query);
    if !visible_indices.is_empty() && *clip.selected_index >= visible_indices.len() {
        *clip.selected_index = visible_indices.len() - 1;
    }

    // Toolbar strip matching Search / AI sub-headers
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), body_height),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                let img_cnt = clip
                    .entries
                    .iter()
                    .filter(|e| e.kind == ClipboardEntryKind::Image)
                    .count();
                let txt_cnt = clip.entries.len().saturating_sub(img_cnt);
                ui.label(
                    RichText::new(format!(
                        "{} ITEMS  ·  {} TEXT  ·  {} SCREENSHOTS  (CLICK OR ENTER TO PASTE)",
                        visible_indices.len(),
                        txt_cnt,
                        img_cnt,
                    ))
                    .font(FontId::new(10.0, broad_sans_family()))
                    .color(palette.ink_muted),
                );
            });
            ui.add_space(6.0);
            draw_hairline(ui, palette.rule);

            if visible_indices.is_empty() {
                render_empty_clipboard(
                    ui,
                    palette,
                    query,
                    clip.entries.is_empty(),
                    body_height - 36.0,
                );
                return;
            }

            let pane_h = (body_height - 34.0).max(160.0);
            let total_w = ui.available_width();
            let left_w = (total_w * 0.56).floor();
            let right_w = (total_w - left_w - 1.0).max(200.0);

            ui.horizontal_top(|ui| {
                // Left column: clipboard items list
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, pane_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("clipboard_list_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add_space(6.0);
                                let card_w = (left_w - 28.0).max(180.0);
                                for (vis_idx, &entry_idx) in visible_indices.iter().enumerate() {
                                    let entry = clip.entries[entry_idx].clone();
                                    let is_selected = vis_idx == *clip.selected_index;
                                    let row_clicked = render_clipboard_row(
                                        ui,
                                        palette,
                                        &entry,
                                        is_selected,
                                        clip.ocr_busy_id == Some(entry.id),
                                        card_w,
                                        clip.thumbnails,
                                        cmds,
                                    );
                                    if row_clicked {
                                        *clip.selected_index = vis_idx;
                                        cmds.push(LauncherUiCommand::ClipboardPasteItem(entry.id));
                                    }
                                    ui.add_space(4.0);
                                }
                                ui.add_space(8.0);
                            });
                    },
                );

                // Vertical hairline divider
                let (sep_rect, _) =
                    ui.allocate_exact_size(Vec2::new(1.0, pane_h), egui::Sense::hover());
                ui.painter()
                    .rect_filled(sep_rect, CornerRadius::ZERO, palette.rule);

                // Right column: preview + Extract Text (OCR) inspector
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, pane_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        let sel_entry = visible_indices
                            .get(*clip.selected_index)
                            .and_then(|&idx| clip.entries.get(idx))
                            .cloned();
                        if let Some(entry) = sel_entry {
                            egui::ScrollArea::vertical()
                                .id_salt("clipboard_inspector_scroll")
                                .max_height(pane_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    render_clipboard_inspector(
                                        ui,
                                        palette,
                                        &entry,
                                        right_w,
                                        pane_h,
                                        clip.ocr_busy_id == Some(entry.id),
                                        clip.ocr_last_elapsed_ms
                                            .and_then(|(id, ms)| (id == entry.id).then_some(ms)),
                                        clip.thumbnails,
                                        cmds,
                                    );
                                });
                        }
                    },
                );
            });
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn render_clipboard_row(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    entry: &ClipboardEntry,
    is_selected: bool,
    ocr_busy: bool,
    card_w: f32,
    thumbnails: &mut HashMap<i64, TextureHandle>,
    cmds: &mut Vec<LauncherUiCommand>,
) -> bool {
    let ctx = ui.ctx().clone();
    let tex = if entry.kind == ClipboardEntryKind::Image {
        entry
            .image_path
            .as_deref()
            .and_then(|p| ensure_thumbnail(&ctx, thumbnails, entry.id, p))
    } else {
        None
    };

    let fill = if is_selected {
        palette.parchment
    } else {
        palette.canvas
    };
    let stroke = if is_selected {
        Stroke::new(1.2, palette.terracotta)
    } else {
        palette.hairline_stroke()
    };
    let radius =
        CornerRadius::same((palette.tokens.effect.corner_radius * 0.5).clamp(0.0, 8.0) as u8);

    let mut action_button_clicked = false;
    let mut row_clicked = false;

    ui.horizontal(|ui| {
        ui.add_space(16.0);
        let frame_resp = egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(radius)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width((card_w - 20.0).max(160.0));
                ui.horizontal(|ui| {
                    // Left preview thumb or TXT badge
                    if let Some(tex_handle) = &tex {
                        let thumb_size = Vec2::new(64.0, 42.0);
                        let (trect, _) = ui.allocate_exact_size(thumb_size, egui::Sense::hover());
                        ui.painter().rect_filled(
                            trect,
                            CornerRadius::same(2),
                            palette.canvas_hover,
                        );
                        let fit = fit_aspect_rect(trect, tex_handle.size_vec2());
                        ui.painter().image(
                            tex_handle.id(),
                            fit,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        let badge_rect = Vec2::new(38.0, 38.0);
                        let (brect, _) = ui.allocate_exact_size(badge_rect, egui::Sense::hover());
                        ui.painter().rect(
                            brect,
                            CornerRadius::same(3),
                            palette.capsule_alt_bg,
                            palette.hairline_stroke(),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            brect.center(),
                            egui::Align2::CENTER_CENTER,
                            "TXT",
                            FontId::new(10.0, mono_medium_family()),
                            if is_selected {
                                palette.terracotta
                            } else {
                                palette.ink_muted
                            },
                        );
                    }

                    ui.add_space(8.0);

                    // Title + snippet
                    let inner_text_w = (card_w - 200.0).max(90.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(inner_text_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let title = match entry.kind {
                            ClipboardEntryKind::Image => format!(
                                "Screenshot  {}x{}{}",
                                entry.image_width,
                                entry.image_height,
                                if ocr_busy {
                                    "  [OCR...]"
                                } else if entry.extracted_text.is_some() {
                                    "  [OCR]"
                                } else {
                                    ""
                                }
                            ),
                            ClipboardEntryKind::Text => {
                                let raw = entry.text_content.as_deref().unwrap_or("");
                                single_line_preview(raw, 48)
                            }
                        };
                        ui.label(
                            RichText::new(title)
                                .font(FontId::new(12.5, mono_medium_family()))
                                .color(palette.ink),
                        );

                        let sub = match entry.kind {
                            ClipboardEntryKind::Image => {
                                if let Some(ocr) = &entry.extracted_text {
                                    if ocr.trim().is_empty() {
                                        "No text found in image".to_string()
                                    } else {
                                        single_line_preview(ocr, 54)
                                    }
                                } else {
                                    format!(
                                        "{}  ·  Click to paste image",
                                        format_age(entry.last_used_epoch_secs)
                                    )
                                }
                            }
                            ClipboardEntryKind::Text => {
                                let len = entry
                                    .text_content
                                    .as_ref()
                                    .map(|s| s.chars().count())
                                    .unwrap_or(0);
                                format!(
                                    "{len} chars  ·  {}",
                                    format_age(entry.last_used_epoch_secs)
                                )
                            }
                        };
                        ui.label(
                            RichText::new(sub)
                                .font(FontId::new(10.5, mono_family()))
                                .color(palette.ink_muted),
                        );
                    });

                    // Inline action buttons right-aligned (do not paste row when clicked)
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let del_btn = mini_pill(ui, palette, "×", false);
                        if del_btn.on_hover_text("Delete clip").clicked() {
                            action_button_clicked = true;
                            cmds.push(LauncherUiCommand::ClipboardDeleteItem(entry.id));
                        }
                        let pin_lbl = if entry.pinned { "PIN*" } else { "PIN" };
                        if mini_pill(ui, palette, pin_lbl, entry.pinned)
                            .on_hover_text("Pin / Unpin clip")
                            .clicked()
                        {
                            action_button_clicked = true;
                            cmds.push(LauncherUiCommand::ClipboardTogglePin(entry.id));
                        }
                        if entry.kind == ClipboardEntryKind::Image {
                            let lbl = if ocr_busy { "..." } else { "OCR" };
                            if mini_pill(ui, palette, lbl, false)
                                .on_hover_text("Extract text from screenshot locally")
                                .clicked()
                                && !ocr_busy
                            {
                                action_button_clicked = true;
                                cmds.push(LauncherUiCommand::ClipboardExtractText(entry.id));
                            }
                        }
                    });
                });
            });

        let interact = frame_resp.response.interact(egui::Sense::click());
        if interact.hovered() && !action_button_clicked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if interact.clicked() && !action_button_clicked {
            row_clicked = true;
        }
    });

    row_clicked
}

#[allow(clippy::too_many_arguments)]
fn render_clipboard_inspector(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    entry: &ClipboardEntry,
    right_w: f32,
    pane_h: f32,
    ocr_busy: bool,
    ocr_elapsed_ms: Option<u64>,
    thumbnails: &mut HashMap<i64, TextureHandle>,
    cmds: &mut Vec<LauncherUiCommand>,
) {
    let ctx = ui.ctx().clone();
    let pad_w = (right_w - 32.0).max(160.0);

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.set_width(pad_w);
            ui.set_max_height((pane_h - 16.0).max(120.0));

            let header = match entry.kind {
                ClipboardEntryKind::Image => format!(
                    "SCREENSHOT CAPTURE  ·  {}×{}",
                    entry.image_width, entry.image_height
                ),
                ClipboardEntryKind::Text => format!(
                    "TEXT CLIP  ·  {} CHARS",
                    entry.text_content.as_ref().map(|s| s.chars().count()).unwrap_or(0)
                ),
            };
            ui.label(
                RichText::new(header)
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            match entry.kind {
                ClipboardEntryKind::Image => {
                    if let Some(tex) = entry
                        .image_path
                        .as_deref()
                        .and_then(|p| ensure_thumbnail(&ctx, thumbnails, entry.id, p))
                    {
                        let box_h = 148.0;
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(pad_w, box_h),
                            egui::Sense::click(),
                        );
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(4),
                            palette.parchment,
                            palette.hairline_stroke(),
                            egui::StrokeKind::Inside,
                        );
                        let fit = fit_aspect_rect(rect.shrink(6.0), tex.size_vec2());
                        ui.painter().image(
                            tex.id(),
                            fit,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        if resp
                            .on_hover_text("Click to paste screenshot to active input box")
                            .clicked()
                        {
                            cmds.push(LauncherUiCommand::ClipboardPasteItem(entry.id));
                        }
                    }

                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        if action_pill(ui, palette, "PASTE SCREENSHOT (ENTER)", true).clicked() {
                            cmds.push(LauncherUiCommand::ClipboardPasteItem(entry.id));
                        }
                        let ocr_lbl = if ocr_busy {
                            "EXTRACTING TEXT..."
                        } else if entry.extracted_text.is_some() {
                            "RE-EXTRACT TEXT"
                        } else {
                            "EXTRACT TEXT (OCR)"
                        };
                        if action_pill(
                            ui,
                            palette,
                            ocr_lbl,
                            entry.extracted_text.is_none() && !ocr_busy,
                        )
                        .clicked()
                            && !ocr_busy
                        {
                            cmds.push(LauncherUiCommand::ClipboardExtractText(entry.id));
                        }
                    });

                    ui.add_space(8.0);
                    draw_hairline(ui, palette.rule);
                    ui.add_space(6.0);

                    if ocr_busy {
                        const OCR_LOADING_PHRASES: &[&str] = &[
                            "Loading text...",
                            "Reading image text...",
                            "Scanning for text...",
                            "Extracting text...",
                        ];
                        let phase = ((ui.input(|i| i.time) * 1.5) as usize) % OCR_LOADING_PHRASES.len();
                        ui.label(
                            RichText::new(OCR_LOADING_PHRASES[phase])
                                .font(FontId::new(11.5, mono_family()))
                                .color(palette.accent_ink),
                        );
                    } else if let Some(ocr_text) = &entry.extracted_text {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("EXTRACTED TEXT")
                                    .font(FontId::new(10.0, broad_sans_family()))
                                    .color(palette.ink_muted),
                            );
                            if let Some(ms) = ocr_elapsed_ms {
                                ui.label(
                                    RichText::new(format!("({ms} ms)"))
                                        .font(FontId::new(10.0, mono_family()))
                                        .color(palette.accent_ink),
                                );
                            }
                        });
                        ui.add_space(4.0);

                        if ocr_text.trim().is_empty() {
                            ui.label(
                                RichText::new("No readable text detected in this screenshot.")
                                    .font(FontId::new(11.5, mono_family()))
                                    .color(palette.ink_muted),
                            );
                        } else {
                            egui::Frame::new()
                                .fill(palette.parchment)
                                .stroke(palette.hairline_stroke())
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt(("ocr_text_scroll", entry.id))
                                        .max_height((pane_h - 320.0).max(80.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(ocr_text)
                                                    .font(FontId::new(12.0, mono_family()))
                                                    .color(palette.ink),
                                            );
                                        });
                                });

                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                if action_pill(ui, palette, "PASTE EXTRACTED TEXT", true).clicked()
                                {
                                    cmds.push(LauncherUiCommand::ClipboardPasteText(
                                        ocr_text.clone(),
                                    ));
                                }
                                if action_pill(ui, palette, "COPY TEXT", false).clicked() {
                                    cmds.push(LauncherUiCommand::CopyText(ocr_text.clone()));
                                }
                                if action_pill(ui, palette, "ASK AI", false).clicked() {
                                    cmds.push(LauncherUiCommand::ClipboardAskAi(ocr_text.clone()));
                                }
                            });
                        }
                    } else {
                        ui.label(
                            RichText::new(
                                "Click 'EXTRACT TEXT (OCR)' to extract selectable text from this screenshot locally.",
                            )
                            .font(FontId::new(11.0, mono_family()))
                            .color(palette.ink_muted),
                        );
                    }
                }
                ClipboardEntryKind::Text => {
                    let body = entry.text_content.as_deref().unwrap_or("");
                    egui::Frame::new()
                        .fill(palette.parchment)
                        .stroke(palette.hairline_stroke())
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width((pad_w - 20.0).max(120.0));
                            egui::ScrollArea::vertical()
                                .id_salt(("clip_text_scroll", entry.id))
                                .max_height((pane_h - 140.0).max(110.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(body)
                                            .font(FontId::new(12.5, mono_family()))
                                            .color(palette.ink),
                                    );
                                });
                        });

                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        if action_pill(ui, palette, "PASTE TEXT (ENTER)", true).clicked() {
                            cmds.push(LauncherUiCommand::ClipboardPasteItem(entry.id));
                        }
                        if action_pill(ui, palette, "COPY ONLY", false).clicked() {
                            cmds.push(LauncherUiCommand::CopyText(body.to_string()));
                        }
                        if action_pill(ui, palette, "ASK AI", false).clicked() {
                            cmds.push(LauncherUiCommand::ClipboardAskAi(body.to_string()));
                        }
                    });
                }
            }
        });
    });
}

fn render_empty_clipboard(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    query: &str,
    history_empty: bool,
    height: f32,
) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), height.max(120.0)),
        Layout::top_down(Align::Center),
        |ui| {
            ui.add_space((height * 0.25).max(24.0));
            let title = if history_empty {
                "Clipboard History Is Waiting"
            } else if !query.trim().is_empty() {
                "No Matching Clipboard Items"
            } else {
                "No Items In This Filter"
            };
            ui.label(
                RichText::new(title)
                    .font(FontId::new(22.0, serif_italic_family()))
                    .color(palette.ink),
            );
            ui.add_space(8.0);
            let sub = if history_empty {
                "Copy text or take a screenshot — AQIRO captures it automatically.\nClick any item to paste directly into your active input box, or extract text from screenshots."
            } else {
                "Try clearing the filter or search query."
            };
            ui.label(
                RichText::new(sub)
                    .font(FontId::new(12.0, mono_family()))
                    .color(palette.ink_muted),
            );
        },
    );
}

fn ensure_thumbnail(
    ctx: &egui::Context,
    cache: &mut HashMap<i64, TextureHandle>,
    id: i64,
    path: &Path,
) -> Option<TextureHandle> {
    if let Some(existing) = cache.get(&id) {
        return Some(existing.clone());
    }
    let img = image::open(path).ok()?;
    let (w, h) = (img.width(), img.height());
    let resized = if w > 420 || h > 280 {
        img.resize(420, 280, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let tex = ctx.load_texture(
        format!("clip_thumb_{id}"),
        color_img,
        TextureOptions::LINEAR,
    );
    cache.insert(id, tex.clone());
    Some(tex)
}

fn fit_aspect_rect(container: egui::Rect, img_size: Vec2) -> egui::Rect {
    if img_size.x <= 0.0 || img_size.y <= 0.0 {
        return container;
    }
    let scale = (container.width() / img_size.x).min(container.height() / img_size.y);
    let w = img_size.x * scale;
    let h = img_size.y * scale;
    egui::Rect::from_center_size(container.center(), Vec2::new(w, h))
}

fn mini_pill(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    active: bool,
) -> egui::Response {
    let (fill, fg, stroke) = if active {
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
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(3))
        .min_size(Vec2::new(22.0, 20.0)),
    )
}

fn action_pill(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    primary: bool,
) -> egui::Response {
    let (fill, fg, stroke) = if primary {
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
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(64.0, 28.0)),
    )
}

fn single_line_preview(s: &str, max_chars: usize) -> String {
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn format_age(epoch_secs: i64) -> String {
    let diff = Utc::now().timestamp().saturating_sub(epoch_secs);
    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

fn draw_hairline(ui: &mut egui::Ui, color: Color32) {
    let rect = ui.available_rect_before_wrap();
    let y = rect.top();
    ui.painter().line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        Stroke::new(1.0, color),
    );
    ui.add_space(1.0);
}
