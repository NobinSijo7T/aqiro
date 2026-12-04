use crate::fonts::{
    broad_sans_family, mono_bold_family, mono_family, mono_medium_family, serif_family,
};
use crate::patterns::render_pattern_overlay;
use crate::theme::{ThemePalette, to_color32, to_color32_opaque};
use crate::views::settings::editorial_slider;
use aqiro_core::{
    AdaptiveIntensity, AdaptiveMode, AdaptiveScope, AdaptiveSource, AdaptiveUpdateBehavior,
    AppConfig, CachedAdaptiveSnapshot, PatternConfig, PatternPlacement, PatternStyle, ThemeMode,
};
use aqiro_theme::{RgbaColor, ThemeDefinition, ThemeManager, ThemeRegistry, ThemeTokens};
use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Stroke, Vec2,
};

#[derive(Debug, Clone, Default)]
pub struct ThemeStudioUiState {
    pub preview_theme_id: Option<String>,
    pub adaptive_status: String,
    pub adaptive_extracting: bool,
    pub adaptive_browsing: bool,
    pub background_image_input: String,
    pub background_image_browsing: bool,
    pub adaptive_source_label: String,
    pub adaptive_auto_supported: bool,
    pub available_monitors: Vec<String>,
    pub manual_image_input: String,
    pub pending_snapshot: Option<CachedAdaptiveSnapshot>,
    pub import_json_input: String,
    pub feedback: Option<(bool, String)>,
}

pub enum ThemeStudioCommand {
    ApplyTheme(String),
    PreviewTheme(Option<String>),
    RestorePreviousTheme,
    ResetAqiroDefault,
    BrightnessChanged,
    PatternChanged,
    AdaptiveConfigChanged,
    RefreshWallpaperPalette,
    BrowseManualWallpaper,
    LoadManualWallpaper(String),
    BrowseBackgroundImage,
    SetBackgroundImage(String),
    ClearBackgroundImage,
    BackgroundImageChanged,
    ApplyAdaptivePreview,
    CancelAdaptivePreview,
    ResetAdaptive,
    ExportCurrentTheme,
    ImportThemeJson(String),
}

pub struct ThemeStudioViewContext<'a> {
    pub config: &'a mut AppConfig,
    pub registry: &'a ThemeRegistry,
    pub studio: &'a mut ThemeStudioUiState,
    pub system_is_dark: bool,
    pub active_tokens: &'a ThemeTokens,
}

pub fn render_appearance_studio(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    ctx: &mut ThemeStudioViewContext<'_>,
) -> Vec<ThemeStudioCommand> {
    let mut cmds = Vec::new();
    let max_w = (ui.available_width() - 8.0).max(300.0);

    // 1. Brightness & General Controls
    studio_section_header(ui, palette, "Brightness & Surface");
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Color Mode");
        ui.add_space(10.0);
        let follow_label = if cfg!(windows) {
            "Follow Windows"
        } else {
            "Follow System"
        };
        for (mode, label) in [
            (ThemeMode::Light, "Light"),
            (ThemeMode::Dark, "Dark"),
            (ThemeMode::System, follow_label),
        ] {
            let selected = ctx.config.appearance.theme == mode;
            if studio_capsule(ui, palette, label, selected).clicked() {
                ctx.config.appearance.theme = mode;
                cmds.push(ThemeStudioCommand::BrightnessChanged);
            }
            ui.add_space(4.0);
        }
    });

    ui.add_space(10.0);
    if editorial_slider(
        ui,
        palette,
        "Window Opacity",
        &mut ctx.config.appearance.opacity,
        0.60..=1.0,
        "",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Blur Intensity (Windows)",
        &mut ctx.config.appearance.blur_intensity,
        0.0..=1.0,
        "",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Corner Radius Override",
        &mut ctx.config.appearance.border_radius,
        0.0..=24.0,
        "px",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Base Font Size",
        &mut ctx.config.appearance.font_size,
        14.0..=18.0,
        "px",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Icon Scale",
        &mut ctx.config.appearance.icon_size,
        20.0..=32.0,
        "px",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    ui.add_space(4.0);
    if ui
        .checkbox(
            &mut ctx.config.appearance.enable_windows_backdrop,
            "Enable Windows 11 Mica / Acrylic Backdrop",
        )
        .changed()
    {
        if ctx.config.appearance.enable_windows_backdrop && ctx.config.appearance.opacity > 0.88 {
            ctx.config.appearance.opacity = if ctx.config.appearance.blur_intensity >= 0.45 {
                0.72
            } else {
                0.80
            };
        }
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if ctx.config.appearance.enable_windows_backdrop {
        let hint = if cfg!(windows) {
            "Active: Mica below 0.45 blur, Acrylic at 0.45+ blur (requires translucent opacity)."
        } else {
            "Saved to config — native DWM Mica / Acrylic backdrop applies on Windows 11."
        };
        ui.label(
            RichText::new(hint)
                .font(FontId::new(10.5, mono_family()))
                .color(palette.ink_muted),
        );
    }
    if ui
        .checkbox(
            &mut ctx.config.appearance.show_animations,
            "Enable Smooth Theme & Mode Transitions",
        )
        .changed()
    {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }

    ui.add_space(18.0);
    // 2. Theme Collection Gallery
    studio_section_header(ui, palette, "Themes Collection");
    ui.horizontal_wrapped(|ui| {
        if let Some(prev) = &ctx.config.appearance.previous_theme_id
            && studio_capsule(ui, palette, &format!("RESTORE ({prev})"), false).clicked()
        {
            cmds.push(ThemeStudioCommand::RestorePreviousTheme);
        }
        if studio_capsule(ui, palette, "RESET AQIRO DEFAULT", false).clicked() {
            cmds.push(ThemeStudioCommand::ResetAqiroDefault);
        }
        if ctx.studio.preview_theme_id.is_some()
            && studio_capsule(ui, palette, "CANCEL PREVIEW", false).clicked()
        {
            cmds.push(ThemeStudioCommand::PreviewTheme(None));
        }
    });
    ui.add_space(10.0);

    let effective_is_dark =
        ThemeManager::resolve_is_dark(&ctx.config.appearance, ctx.system_is_dark);
    let grid_w = (max_w - 16.0).max(260.0);
    let cols = if grid_w >= 580.0 { 2 } else { 1 };
    let gap = 12.0;
    let card_w = ((grid_w - gap * (cols as f32 - 1.0)) / cols as f32)
        .floor()
        .max(240.0);

    let all_themes: Vec<&ThemeDefinition> = ctx.registry.all_themes();
    for row in all_themes.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for def in row {
                let is_active = ctx.config.appearance.active_theme_id == def.id;
                let is_previewing = ctx.studio.preview_theme_id.as_deref() == Some(def.id.as_str());
                let card_action = render_theme_card_preview(
                    ui,
                    palette,
                    def,
                    effective_is_dark,
                    card_w,
                    is_active,
                    is_previewing,
                );
                match card_action {
                    ThemeCardAction::Apply => {
                        cmds.push(ThemeStudioCommand::ApplyTheme(def.id.clone()));
                    }
                    ThemeCardAction::Preview => {
                        cmds.push(ThemeStudioCommand::PreviewTheme(Some(def.id.clone())));
                    }
                    ThemeCardAction::None => {}
                }
            }
        });
        ui.add_space(10.0);
    }

    ui.add_space(14.0);
    // 3. Pattern & Texture Studio
    studio_section_header(ui, palette, "Patterns and Textures");
    if ui
        .checkbox(
            &mut ctx.config.appearance.pattern.enabled,
            "Enable subtle decorative background patterns",
        )
        .changed()
    {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new("PATTERN STYLE")
            .font(FontId::new(10.0, broad_sans_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for style in PatternStyle::SELECTABLE {
            let sel = ctx.config.appearance.pattern.style == style;
            if studio_capsule(ui, palette, style.display_name(), sel).clicked() {
                ctx.config.appearance.pattern.style = style;
                cmds.push(ThemeStudioCommand::PatternChanged);
            }
        }
    });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Placement");
        ui.add_space(8.0);
        for pl in PatternPlacement::ALL {
            let sel = ctx.config.appearance.pattern.placement == pl;
            if studio_capsule(ui, palette, pl.display_name(), sel).clicked() {
                ctx.config.appearance.pattern.placement = pl;
                cmds.push(ThemeStudioCommand::PatternChanged);
            }
        }
    });
    ui.add_space(8.0);
    if editorial_slider(
        ui,
        palette,
        "Pattern Opacity",
        &mut ctx.config.appearance.pattern.opacity,
        0.0..=0.45,
        "",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Pattern Scale",
        &mut ctx.config.appearance.pattern.scale,
        0.5..=2.2,
        "",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Pattern Intensity",
        &mut ctx.config.appearance.pattern.intensity,
        0.0..=1.5,
        "",
    ) {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }
    if editorial_slider(
        ui,
        palette,
        "Wallpaper Tint Strength",
        &mut ctx.config.appearance.wallpaper_tint_strength,
        0.0..=0.45,
        "",
    ) {
        cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
    }

    // 2b. Custom Launcher Background Image (.png / .jpg)
    ui.add_space(12.0);
    studio_section_header(ui, palette, "Background Wallpaper (.png / .jpg)");
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Display a local .png or .jpg image behind AQIRO while keeping text readable.",
        )
        .font(FontId::new(11.0, mono_family()))
        .color(palette.ink_muted),
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Image File");
        ui.add_space(8.0);
        let input_w = (max_w - 340.0).clamp(160.0, 310.0);
        let bg_edit = ui.add(
            egui::TextEdit::singleline(&mut ctx.studio.background_image_input)
                .hint_text("Select or paste a .png / .jpg path...")
                .desired_width(input_w)
                .font(FontId::new(11.5, mono_family())),
        );
        let bg_enter = bg_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let bg_browse_lbl = if ctx.studio.background_image_browsing {
            "BROWSING..."
        } else {
            "BROWSE IMAGE..."
        };
        if ui
            .add_enabled(
                !ctx.studio.background_image_browsing,
                egui::Button::new(
                    RichText::new(bg_browse_lbl)
                        .font(FontId::new(10.0, mono_medium_family()))
                        .color(palette.capsule_alt_ink),
                )
                .fill(palette.capsule_alt_bg)
                .stroke(palette.hairline_stroke())
                .corner_radius(palette.capsule_radius)
                .min_size(Vec2::new(96.0, 24.0)),
            )
            .clicked()
        {
            cmds.push(ThemeStudioCommand::BrowseBackgroundImage);
        }
        if bg_enter || studio_capsule(ui, palette, "APPLY", false).clicked() {
            let p = ctx.studio.background_image_input.trim().to_string();
            if !p.is_empty() {
                cmds.push(ThemeStudioCommand::SetBackgroundImage(p));
            }
        }
        if ctx.config.appearance.background_image_path.is_some()
            && studio_capsule(ui, palette, "CLEAR", false).clicked()
        {
            cmds.push(ThemeStudioCommand::ClearBackgroundImage);
        }
    });
    if editorial_slider(
        ui,
        palette,
        "Background Image Opacity",
        &mut ctx.config.appearance.background_image_opacity,
        0.05..=0.85,
        "",
    ) {
        cmds.push(ThemeStudioCommand::BackgroundImageChanged);
    }
    ui.add_space(4.0);
    if ui
        .checkbox(
            &mut ctx.config.appearance.pattern.animate,
            "Enable gentle pattern motion (pauses under reduced motion)",
        )
        .changed()
    {
        cmds.push(ThemeStudioCommand::PatternChanged);
    }

    ui.add_space(18.0);
    // 4. Adaptive Theme: Wallpaper Intelligence
    studio_section_header(ui, palette, "Adaptive Theme — Wallpaper Intelligence");
    ui.label(
        RichText::new("Let AQIRO's colours evolve with your desktop wallpaper.")
            .font(FontId::new(11.5, mono_family()))
            .color(palette.ink_muted),
    );
    ui.add_space(8.0);

    if ui
        .checkbox(
            &mut ctx.config.appearance.adaptive.enabled,
            "Enable Adaptive Theme (local palette extraction, zero cloud calls)",
        )
        .changed()
    {
        cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
    }

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Adaptation Source");
        ui.add_space(8.0);
        for src in AdaptiveSource::ALL {
            let sel = ctx.config.appearance.adaptive.source == src;
            if studio_capsule(ui, palette, src.display_name(), sel).clicked() {
                ctx.config.appearance.adaptive.source = src;
                if src == AdaptiveSource::Disabled {
                    ctx.config.appearance.adaptive.enabled = false;
                } else if src == AdaptiveSource::ManualImage {
                    ctx.config.appearance.adaptive.mode = AdaptiveMode::ManualWallpaper;
                }
                cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Adaptation Mode");
        ui.add_space(8.0);
        for mode in AdaptiveMode::ALL {
            let sel = ctx.config.appearance.adaptive.mode == mode;
            if studio_capsule(ui, palette, mode.display_name(), sel).clicked() {
                ctx.config.appearance.adaptive.mode = mode;
                if mode == AdaptiveMode::ManualWallpaper {
                    ctx.config.appearance.adaptive.source = AdaptiveSource::ManualImage;
                } else if ctx.config.appearance.adaptive.source == AdaptiveSource::ManualImage {
                    ctx.config.appearance.adaptive.source = AdaptiveSource::DesktopWallpaper;
                }
                cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Intensity");
        ui.add_space(8.0);
        for int in AdaptiveIntensity::ALL {
            let sel = ctx.config.appearance.adaptive.intensity == int;
            if studio_capsule(ui, palette, int.display_name(), sel).clicked() {
                ctx.config.appearance.adaptive.intensity = int;
                cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Update Timing");
        ui.add_space(8.0);
        for upd in AdaptiveUpdateBehavior::ALL {
            let sel = ctx.config.appearance.adaptive.update_behavior == upd;
            if studio_capsule(ui, palette, upd.display_name(), sel).clicked() {
                ctx.config.appearance.adaptive.update_behavior = upd;
                cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Apply Scope");
        ui.add_space(8.0);
        for sc in AdaptiveScope::ALL {
            let sel = ctx.config.appearance.adaptive.scope == sc;
            if studio_capsule(ui, palette, sc.display_name(), sel).clicked() {
                ctx.config.appearance.adaptive.scope = sc;
                cmds.push(ThemeStudioCommand::AdaptiveConfigChanged);
            }
        }
    });

    if ctx.studio.available_monitors.len() > 1 {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            studio_label(ui, palette, "Target Monitor");
            ui.add_space(8.0);
            for (idx, m) in ctx.studio.available_monitors.iter().enumerate() {
                let sel = ctx
                    .config
                    .appearance
                    .adaptive
                    .selected_monitor_index
                    .unwrap_or(0)
                    == idx;
                if studio_capsule(ui, palette, m, sel).clicked() {
                    ctx.config.appearance.adaptive.selected_monitor_index = Some(idx);
                    cmds.push(ThemeStudioCommand::RefreshWallpaperPalette);
                }
            }
        });
    }

    // Manual wallpaper image input (supports Browse dialog, Enter key, quoted paths, and drag-and-drop)
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        studio_label(ui, palette, "Manual Image");
        ui.add_space(8.0);
        let input_w = (max_w - 300.0).clamp(180.0, 340.0);
        let edit_resp = ui.add(
            egui::TextEdit::singleline(&mut ctx.studio.manual_image_input)
                .hint_text("PNG, JPG, BMP, or WebP path (or Browse / Drop file)...")
                .desired_width(input_w)
                .font(FontId::new(11.5, mono_family())),
        );
        let enter_submitted =
            edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let browse_label = if ctx.studio.adaptive_browsing {
            "BROWSING..."
        } else {
            "BROWSE..."
        };
        if ui
            .add_enabled(
                !ctx.studio.adaptive_browsing,
                egui::Button::new(
                    RichText::new(browse_label)
                        .font(FontId::new(10.0, mono_medium_family()))
                        .color(palette.capsule_alt_ink),
                )
                .fill(palette.capsule_alt_bg)
                .stroke(palette.hairline_stroke())
                .corner_radius(palette.capsule_radius)
                .min_size(Vec2::new(72.0, 24.0)),
            )
            .clicked()
        {
            cmds.push(ThemeStudioCommand::BrowseManualWallpaper);
        }
        if enter_submitted || studio_capsule(ui, palette, "USE IMAGE", false).clicked() {
            let p = ctx.studio.manual_image_input.trim().to_string();
            if p.is_empty() {
                ctx.studio.adaptive_status =
                    "Choose Browse, drop an image here, or paste a file path first.".to_string();
            } else {
                cmds.push(ThemeStudioCommand::LoadManualWallpaper(p));
            }
        }
    });

    // Status & Palette comparison card
    ui.add_space(10.0);
    let active_def = ctx.registry.get(&ctx.config.appearance.active_theme_id);
    let base_variant = active_def.resolve_variant(effective_is_dark);
    let snapshot_ref = ctx.studio.pending_snapshot.as_ref().or(ctx
        .config
        .appearance
        .adaptive
        .cached_snapshot
        .as_ref());

    egui::Frame::new()
        .fill(palette.parchment)
        .stroke(palette.hairline_stroke())
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_max_width((max_w - 24.0).max(240.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("ADAPTIVE PALETTE PREVIEW")
                        .font(FontId::new(10.0, broad_sans_family()))
                        .color(palette.accent_ink),
                );
                if !ctx.studio.adaptive_status.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(&ctx.studio.adaptive_status)
                            .font(FontId::new(11.0, mono_medium_family()))
                            .color(if ctx.studio.adaptive_extracting {
                                palette.terracotta
                            } else {
                                palette.ink_muted
                            }),
                    );
                }
            });

            if !ctx.studio.adaptive_auto_supported
                && ctx.config.appearance.adaptive.source == AdaptiveSource::DesktopWallpaper
            {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Automatic wallpaper detection is unavailable in this environment — switch source to Manual Image above.",
                    )
                    .font(FontId::new(11.0, mono_family()))
                    .color(palette.danger),
                );
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Original Theme Swatches
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("BASE THEME")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(4.0);
                    render_swatch_row(ui, &base_variant.preview_swatches());
                });

                ui.add_space(18.0);

                // Extracted Wallpaper Swatches
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("WALLPAPER")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(4.0);
                    if let Some(snap) = snapshot_ref {
                        let wp_colors: Vec<RgbaColor> = snap
                            .extracted_swatches
                            .iter()
                            .take(5)
                            .filter_map(|s| RgbaColor::from_hex(&s.hex).ok())
                            .collect();
                        render_swatch_row(ui, &wp_colors);
                    } else {
                        ui.label(
                            RichText::new("Not extracted yet")
                                .font(FontId::new(10.5, mono_family()))
                                .color(palette.ink_muted),
                        );
                    }
                });

                ui.add_space(18.0);

                // Final Validated Adaptive Swatches
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("FINAL PALETTE")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(4.0);
                    if let Some(snap) = snapshot_ref {
                        let derived: Vec<RgbaColor> = snap
                            .derived_preview_hexes
                            .iter()
                            .filter_map(|h| RgbaColor::from_hex(h).ok())
                            .collect();
                        render_swatch_row(ui, &derived);
                    } else {
                        render_swatch_row(ui, &ctx.active_tokens.preview_swatches());
                    }
                });
            });

            if let Some(snap) = snapshot_ref
                && snap.contrast_adjusted
            {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("WCAG Contrast adjustment applied automatically to preserve readability.")
                        .font(FontId::new(10.5, mono_medium_family()))
                        .color(palette.accent_ink),
                );
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !ctx.studio.adaptive_extracting,
                        egui::Button::new(
                            RichText::new(if ctx.studio.adaptive_extracting {
                                "EXTRACTING..."
                            } else {
                                "REFRESH WALLPAPER PALETTE"
                            })
                            .font(FontId::new(10.5, mono_medium_family()))
                            .color(palette.capsule_ink),
                        )
                        .fill(palette.capsule_bg)
                        .corner_radius(palette.capsule_radius),
                    )
                    .clicked()
                {
                    cmds.push(ThemeStudioCommand::RefreshWallpaperPalette);
                }
                if ctx.studio.pending_snapshot.is_some() {
                    if studio_capsule(ui, palette, "APPLY", true).clicked() {
                        cmds.push(ThemeStudioCommand::ApplyAdaptivePreview);
                    }
                    if studio_capsule(ui, palette, "CANCEL", false).clicked() {
                        cmds.push(ThemeStudioCommand::CancelAdaptivePreview);
                    }
                }
                if studio_capsule(ui, palette, "RESET", false).clicked() {
                    cmds.push(ThemeStudioCommand::ResetAdaptive);
                }
            });
        });

    ui.add_space(18.0);
    // 5. Import / Export Themes
    studio_section_header(ui, palette, "Theme Import & Export");
    ui.horizontal_wrapped(|ui| {
        if studio_capsule(ui, palette, "EXPORT ACTIVE THEME JSON", false).clicked() {
            cmds.push(ThemeStudioCommand::ExportCurrentTheme);
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ctx.studio.import_json_input)
                .hint_text("Paste theme JSON or path to .json theme file...")
                .desired_width((max_w - 170.0).max(180.0))
                .font(FontId::new(11.0, mono_family())),
        );
        if studio_capsule(ui, palette, "IMPORT THEME", false).clicked() {
            let val = ctx.studio.import_json_input.trim().to_string();
            if !val.is_empty() {
                cmds.push(ThemeStudioCommand::ImportThemeJson(val));
            }
        }
    });

    if let Some((ok, msg)) = &ctx.studio.feedback {
        ui.add_space(8.0);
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

    cmds
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeCardAction {
    None,
    Apply,
    Preview,
}

pub fn render_theme_card_preview(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    def: &ThemeDefinition,
    effective_is_dark: bool,
    card_w: f32,
    is_active: bool,
    is_previewing: bool,
) -> ThemeCardAction {
    let mut action = ThemeCardAction::None;
    let tokens = def.resolve_variant(effective_is_dark);
    let inner_w = (card_w - 26.0).max(200.0);

    let border = if is_active || is_previewing {
        Stroke::new(1.5, palette.accent)
    } else {
        palette.hairline_stroke()
    };

    egui::Frame::new()
        .fill(to_color32_opaque(tokens.background.primary))
        .stroke(border)
        .corner_radius(CornerRadius::same(
            tokens.effect.corner_radius.clamp(0.0, 14.0) as u8,
        ))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            // Explicitly force top-down vertical flow because Frame::show inherits
            // the parent row's horizontal layout when placed in a multi-column row.
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                // 1. Live miniature patterned preview strip
                let preview_h = 84.0;
                let (preview_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, preview_h), egui::Sense::hover());
                let painter = ui.painter_at(preview_rect);
                painter.rect_filled(
                    preview_rect,
                    CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 8.0) as u8),
                    to_color32_opaque(tokens.background.secondary),
                );

                let pat_cfg = PatternConfig {
                    enabled: true,
                    style: def.default_pattern,
                    opacity: (def.default_pattern_opacity * 1.4).clamp(0.10, 0.28),
                    scale: 0.72,
                    intensity: 1.0,
                    placement: PatternPlacement::FullCanvas,
                    animate: false,
                };
                render_pattern_overlay(
                    &painter,
                    preview_rect,
                    tokens,
                    &pat_cfg,
                    def.default_pattern,
                    0.0,
                );

                // Mini Search Bar inside preview
                let sb_rect = Rect::from_min_size(
                    Pos2::new(preview_rect.left() + 8.0, preview_rect.top() + 8.0),
                    Vec2::new((preview_rect.width() - 16.0).max(80.0), 20.0),
                );
                painter.rect_filled(
                    sb_rect,
                    CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 6.0) as u8),
                    to_color32_opaque(tokens.search.background),
                );
                painter.rect_stroke(
                    sb_rect,
                    CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 6.0) as u8),
                    Stroke::new(1.0, to_color32_opaque(tokens.border.focus)),
                    egui::StrokeKind::Inside,
                );
                painter.circle_filled(
                    Pos2::new(sb_rect.left() + 10.0, sb_rect.center().y),
                    3.5,
                    to_color32_opaque(tokens.accent.primary),
                );
                painter.text(
                    Pos2::new(sb_rect.left() + 20.0, sb_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Search apps, files...",
                    FontId::new(10.5, mono_family()),
                    to_color32_opaque(tokens.search.placeholder),
                );

                // Mini selected & unselected result rows
                let r1_rect = Rect::from_min_size(
                    Pos2::new(preview_rect.left() + 8.0, preview_rect.top() + 34.0),
                    Vec2::new((preview_rect.width() - 16.0).max(80.0), 19.0),
                );
                painter.rect_filled(
                    r1_rect,
                    CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 4.0) as u8),
                    to_color32_opaque(tokens.result.selected),
                );
                painter.rect_filled(
                    Rect::from_min_size(r1_rect.min, Vec2::new(3.0, r1_rect.height())),
                    CornerRadius::ZERO,
                    to_color32_opaque(tokens.accent.primary),
                );
                painter.text(
                    Pos2::new(r1_rect.left() + 10.0, r1_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Active Result Item",
                    FontId::new(10.5, mono_bold_family()),
                    to_color32_opaque(tokens.result.title),
                );

                let r2_rect = Rect::from_min_size(
                    Pos2::new(preview_rect.left() + 8.0, preview_rect.top() + 56.0),
                    Vec2::new((preview_rect.width() - 16.0).max(80.0), 18.0),
                );
                painter.rect_filled(
                    r2_rect,
                    CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 4.0) as u8),
                    to_color32_opaque(tokens.result.background),
                );
                painter.text(
                    Pos2::new(r2_rect.left() + 10.0, r2_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Secondary Document",
                    FontId::new(10.5, mono_family()),
                    to_color32_opaque(tokens.result.description),
                );

                // 2. Title + Subtitle + Status Badge row
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, 36.0),
                    Layout::left_to_right(Align::TOP),
                    |ui| {
                        let badge_reserve = 68.0;
                        let title_w = (inner_w - badge_reserve - 6.0).max(110.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(title_w, 36.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&def.name)
                                            .font(FontId::new(16.5, serif_family()))
                                            .color(to_color32_opaque(tokens.text.primary)),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(def.subtitle.to_ascii_uppercase())
                                            .font(FontId::new(10.5, broad_sans_family()))
                                            .color(to_color32_opaque(tokens.text.accent)),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                            let badge = if is_active {
                                "ACTIVE"
                            } else if is_previewing {
                                "PREVIEW"
                            } else if tokens.is_dark {
                                "DARK"
                            } else {
                                "LIGHT"
                            };
                            let (badge_bg, badge_fg) = if is_active || is_previewing {
                                (
                                    to_color32_opaque(tokens.accent.primary),
                                    ThemePalette::best_contrast_ink(tokens, tokens.accent.primary),
                                )
                            } else {
                                (
                                    to_color32_opaque(tokens.surface.elevated),
                                    to_color32_opaque(tokens.text.muted),
                                )
                            };
                            egui::Frame::new()
                                .fill(badge_bg)
                                .stroke(Stroke::new(0.8, to_color32_opaque(tokens.border.subtle)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(7, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(badge)
                                            .font(FontId::new(10.5, mono_bold_family()))
                                            .color(badge_fg),
                                    );
                                });
                        });
                    },
                );

                // 3. Description (fixed-height slot so sibling cards match heights cleanly)
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, 32.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&def.description)
                                    .font(FontId::new(11.0, mono_family()))
                                    .color(to_color32_opaque(tokens.text.secondary)),
                            )
                            .wrap(),
                        );
                    },
                );

                // 4. Footer: Swatches + Preview / Apply actions
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        render_swatch_row(ui, &tokens.preview_swatches());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !is_active {
                                let apply_btn = egui::Button::new(
                                    RichText::new("APPLY")
                                        .font(FontId::new(10.5, mono_bold_family()))
                                        .color(ThemePalette::best_contrast_ink(
                                            tokens,
                                            tokens.accent.primary,
                                        )),
                                )
                                .fill(to_color32_opaque(tokens.accent.primary))
                                .corner_radius(CornerRadius::same(14))
                                .min_size(Vec2::new(52.0, 22.0));
                                if ui.add(apply_btn).clicked() {
                                    action = ThemeCardAction::Apply;
                                }
                                let prev_btn = egui::Button::new(
                                    RichText::new(if is_previewing { "LIVE" } else { "PREVIEW" })
                                        .font(FontId::new(10.5, mono_medium_family()))
                                        .color(to_color32_opaque(tokens.text.primary)),
                                )
                                .fill(to_color32_opaque(tokens.surface.elevated))
                                .stroke(Stroke::new(1.0, to_color32_opaque(tokens.border.default)))
                                .corner_radius(CornerRadius::same(14))
                                .min_size(Vec2::new(56.0, 22.0));
                                if ui.add(prev_btn).clicked() {
                                    action = ThemeCardAction::Preview;
                                }
                            }
                        });
                    },
                );
            });
        });

    action
}

fn render_swatch_row(ui: &mut egui::Ui, swatches: &[RgbaColor]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for c in swatches {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(13.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(r, CornerRadius::same(3), to_color32(*c));
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(3),
                Stroke::new(0.7, Color32::from_rgba_unmultiplied(128, 128, 128, 110)),
                egui::StrokeKind::Inside,
            );
        }
    });
}

fn studio_section_header(ui: &mut egui::Ui, palette: &ThemePalette, title: &str) {
    ui.label(
        RichText::new(title)
            .font(FontId::new(22.0, serif_family()))
            .color(palette.ink),
    );
    ui.add_space(6.0);
}

fn studio_label(ui: &mut egui::Ui, palette: &ThemePalette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.0, mono_family()))
            .color(palette.ink_muted),
    );
}

fn studio_capsule(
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
                .font(FontId::new(10.0, mono_medium_family()))
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(48.0, 24.0)),
    )
}
