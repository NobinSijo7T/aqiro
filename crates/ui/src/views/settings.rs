use crate::fonts::{broad_sans_family, mono_family, mono_medium_family, serif_family};
use crate::theme::ThemePalette;
use aqiro_core::{AppConfig, LayoutDensity, ThemeMode};
use aqiro_indexer::IndexStats;
use egui::{Align, Color32, CornerRadius, FontId, Layout, Margin, RichText, Stroke, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Layout,
    Search,
    Behavior,
}

pub enum SettingsCommand {
    Close,
    SaveConfig,
    ResetDefaults,
    RebuildIndex,
    ReapplyHotkey,
    InstallDesktopShortcut,
    SetStartupEnabled(bool),
    ReopenOnboarding,
    OpenLogsDir,
}

pub struct SettingsViewState<'a> {
    pub config: &'a mut AppConfig,
    pub tab: &'a mut SettingsTab,
    pub new_dir_input: &'a mut String,
    pub new_excl_input: &'a mut String,
    pub index_stats: &'a IndexStats,
    pub apps_count: usize,
    pub hotkey_status: &'a str,
    pub startup_status: Option<&'a str>,
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut SettingsViewState<'_>,
) -> Vec<SettingsCommand> {
    let config = &mut *state.config;
    let tab = &mut *state.tab;
    let new_dir_input = &mut *state.new_dir_input;
    let new_excl_input = &mut *state.new_excl_input;
    let index_stats = state.index_stats;
    let apps_count = state.apps_count;
    let hotkey_status = state.hotkey_status;
    let startup_status = state.startup_status;

    let mut cmds = Vec::new();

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

    // Tab Switcher (DESIGN.md View toggle capsule)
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
                    (SettingsTab::Search, "SEARCH & INDEX"),
                    (SettingsTab::Behavior, "BEHAVIOR & HOTKEY"),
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
                            .font(FontId::new(11.0, mono_medium_family()))
                            .color(text_col),
                    )
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(palette.capsule_radius)
                    .min_size(Vec2::new(88.0, 26.0));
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
                    match *tab {
                        SettingsTab::Appearance => render_appearance_tab(ui, palette, config),
                        SettingsTab::Layout => render_layout_tab(ui, palette, config),
                        SettingsTab::Search => render_search_tab(
                            ui,
                            palette,
                            config,
                            new_dir_input,
                            new_excl_input,
                            index_stats,
                            apps_count,
                            &mut cmds,
                        ),
                        SettingsTab::Behavior => render_behavior_tab(
                            ui,
                            palette,
                            config,
                            hotkey_status,
                            startup_status,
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
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "Providers & Tantivy Index");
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

fn render_behavior_tab(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    hotkey_status: &str,
    startup_status: Option<&str>,
    cmds: &mut Vec<SettingsCommand>,
) {
    section_title(ui, palette, "Shortcuts & Behavior");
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
    ui.add_space(12.0);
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
