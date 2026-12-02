use crate::assets::BrandAssets;
use crate::fonts::{
    broad_sans_family, mono_family, mono_medium_family, serif_family, serif_italic_family,
};
use crate::onboarding::motion::{ScreenTransition, WelcomeTimeline};
use crate::theme::ThemePalette;
use aqiro_core::{AppConfig, ThemeMode};
use egui::{
    Align, Color32, CornerRadius, FontId, Key, Layout, Margin, Pos2, Rect, RichText, Stroke,
    TextureHandle, Vec2,
};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingStep {
    Welcome = 0,
    Startup = 1,
    SearchScope = 2,
    Personalize = 3,
    Ready = 4,
}

impl OnboardingStep {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Welcome,
            1 => Self::Startup,
            2 => Self::SearchScope,
            3 => Self::Personalize,
            _ => Self::Ready,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn number_label(self) -> &'static str {
        match self {
            Self::Welcome => "01 / 05",
            Self::Startup => "02 / 05",
            Self::SearchScope => "03 / 05",
            Self::Personalize => "04 / 05",
            Self::Ready => "05 / 05",
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Startup),
            Self::Startup => Some(Self::SearchScope),
            Self::SearchScope => Some(Self::Personalize),
            Self::Personalize => Some(Self::Ready),
            Self::Ready => None,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            Self::Welcome => None,
            Self::Startup => Some(Self::Welcome),
            Self::SearchScope => Some(Self::Startup),
            Self::Personalize => Some(Self::SearchScope),
            Self::Ready => Some(Self::Personalize),
        }
    }
}

pub enum OnboardingCommand {
    StepChanged(OnboardingStep),
    SetStartupEnabled(bool),
    ApplyHotkey(String),
    RestoreDefaultHotkey,
    ThemeChanged,
    SaveProgress,
    CompleteOnboarding,
}

pub struct OnboardingState {
    pub step: OnboardingStep,
    pub timeline: WelcomeTimeline,
    pub transition: Option<ScreenTransition>,
    pub explore_open: bool,
    pub capturing_shortcut: bool,
    pub startup_feedback: Option<(bool, String)>,
    pub shortcut_feedback: Option<(bool, String)>,
    pub custom_folder_input: String,
    pub exclude_folder_input: String,
}

impl OnboardingState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            step: OnboardingStep::from_u8(config.onboarding.last_completed_step),
            timeline: WelcomeTimeline::new(),
            transition: None,
            explore_open: false,
            capturing_shortcut: false,
            startup_feedback: None,
            shortcut_feedback: None,
            custom_folder_input: String::new(),
            exclude_folder_input: String::new(),
        }
    }

    pub fn go_to(&mut self, next: OnboardingStep) {
        let dir = if next.index() >= self.step.index() {
            1.0
        } else {
            -1.0
        };
        self.step = next;
        self.capturing_shortcut = false;
        self.explore_open = false;
        self.transition = Some(ScreenTransition::new(dir));
        if next == OnboardingStep::Welcome {
            self.timeline.reset();
        }
    }
}

pub fn render_onboarding_view(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    assets: &mut BrandAssets,
    reduced_motion: bool,
    hotkey_status_detail: &str,
) -> Vec<OnboardingCommand> {
    let mut cmds = Vec::new();
    let ctx = ui.ctx().clone();

    // Ensure GPU textures are decoded once and cached
    let bg_tex = assets.bg_texture(&ctx).cloned();
    let logo_tex = assets.logo_texture(&ctx).cloned();

    // Repaint only while welcome intro or screen transition is active
    if (state.step == OnboardingStep::Welcome && state.timeline.is_intro_active(reduced_motion))
        || state
            .transition
            .as_ref()
            .is_some_and(ScreenTransition::is_active)
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }

    // Keyboard navigation (disabled while capturing shortcut or typing in text field)
    if state.capturing_shortcut {
        if let Some(captured) = capture_hotkey_from_input(&ctx) {
            state.capturing_shortcut = false;
            if let Some(spec) = captured {
                cmds.push(OnboardingCommand::ApplyHotkey(spec));
            }
        }
    } else if !ctx.egui_wants_keyboard_input() {
        let (enter, back) = ctx.input(|i| {
            (
                i.key_pressed(Key::Enter) && !i.modifiers.any(),
                i.key_pressed(Key::ArrowLeft) && i.modifiers.alt,
            )
        });
        if back && let Some(prev) = state.step.prev() {
            state.go_to(prev);
            cmds.push(OnboardingCommand::StepChanged(prev));
        } else if enter {
            if state.explore_open {
                state.explore_open = false;
            } else if let Some(next) = state.step.next() {
                state.go_to(next);
                cmds.push(OnboardingCommand::StepChanged(next));
            } else {
                cmds.push(OnboardingCommand::CompleteOnboarding);
            }
        }
    }

    if state.step == OnboardingStep::Welcome {
        render_welcome_screen(
            ui,
            palette,
            state,
            bg_tex.as_ref(),
            logo_tex.as_ref(),
            reduced_motion,
            &mut cmds,
        );
        return cmds;
    }

    // Screens 02-05 share calm warm ivory / charcoal editorial layout
    let full_rect = ui.max_rect();
    ui.painter()
        .rect_filled(full_rect, CornerRadius::ZERO, palette.canvas);

    // Subtle transition alpha & horizontal micro-slide
    let (trans_alpha, trans_x) = if let Some(tr) = &state.transition {
        if tr.is_active() {
            tr.sample(reduced_motion)
        } else {
            (1.0, 0.0)
        }
    } else {
        (1.0, 0.0)
    };

    // Compact navigation header (symbol-only icon + step indicator + hairline progress bar)
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        if let Some(tex) = &logo_tex {
            paint_logo_aspect(ui, tex, 24.0, 1.0);
            ui.add_space(10.0);
        }
        ui.label(
            RichText::new("AQIRO")
                .font(FontId::new(18.0, serif_family()))
                .color(palette.ink),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(28.0);
            ui.label(
                RichText::new(state.step.number_label())
                    .font(FontId::new(11.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
        });
    });

    ui.add_space(10.0);
    // Hairline progress rule (terracotta progress over charcoal/ivory rule)
    let bar_rect = Rect::from_min_size(
        Pos2::new(full_rect.left(), ui.cursor().top()),
        Vec2::new(full_rect.width(), 2.0),
    );
    ui.painter().rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(bar_rect.width(), 1.0)),
        CornerRadius::ZERO,
        palette.rule,
    );
    let frac = f32::from(state.step.index() + 1) / 5.0;
    ui.painter().rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(bar_rect.width() * frac, 2.0)),
        CornerRadius::ZERO,
        palette.terracotta,
    );
    ui.add_space(14.0);

    // Body container with gentle horizontal transition
    let footer_h = 58.0;
    let body_h = (ui.available_height() - footer_h).max(200.0);
    let body_rect = Rect::from_min_size(
        Pos2::new(full_rect.left() + trans_x, ui.cursor().top()),
        Vec2::new(full_rect.width(), body_h),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
        ui.multiply_opacity(trans_alpha);
        egui::ScrollArea::vertical()
            .id_salt(("onboarding_body", state.step.index()))
            .auto_shrink([false, false])
            .show(ui, |ui| match state.step {
                OnboardingStep::Welcome => {}
                OnboardingStep::Startup => {
                    render_startup_screen(ui, palette, config, state, logo_tex.as_ref(), &mut cmds);
                }
                OnboardingStep::SearchScope => {
                    render_search_scope_screen(ui, palette, config, state, &mut cmds);
                }
                OnboardingStep::Personalize => {
                    render_personalize_screen(
                        ui,
                        palette,
                        config,
                        state,
                        hotkey_status_detail,
                        &mut cmds,
                    );
                }
                OnboardingStep::Ready => {
                    render_ready_screen(ui, palette, config, logo_tex.as_ref());
                }
            });
    });

    // Charcoal Closing Navigation Band (consistent with DESIGN.md)
    let footer_rect = Rect::from_min_size(
        Pos2::new(full_rect.left(), full_rect.bottom() - footer_h),
        Vec2::new(full_rect.width(), footer_h),
    );
    ui.painter()
        .rect_filled(footer_rect, CornerRadius::ZERO, palette.closing_bg);

    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_rect), |ui| {
        ui.centered_and_justified(|ui| {
            ui.horizontal(|ui| {
                ui.add_space(28.0);
                if let Some(prev) = state.step.prev()
                    && render_closing_capsule(ui, palette, "BACK", false).clicked()
                {
                    state.go_to(prev);
                    cmds.push(OnboardingCommand::StepChanged(prev));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(28.0);
                    match state.step {
                        OnboardingStep::Ready => {
                            if render_closing_capsule(ui, palette, "LAUNCH AQIRO", true).clicked() {
                                cmds.push(OnboardingCommand::CompleteOnboarding);
                            }
                        }
                        OnboardingStep::SearchScope | OnboardingStep::Personalize => {
                            if let Some(next) = state.step.next() {
                                if render_closing_capsule(ui, palette, "CONTINUE", true).clicked() {
                                    state.go_to(next);
                                    cmds.push(OnboardingCommand::StepChanged(next));
                                }
                                ui.add_space(10.0);
                                if render_closing_capsule(ui, palette, "SKIP FOR NOW", false)
                                    .clicked()
                                {
                                    state.go_to(next);
                                    cmds.push(OnboardingCommand::StepChanged(next));
                                }
                            }
                        }
                        _ => {
                            if let Some(next) = state.step.next()
                                && render_closing_capsule(ui, palette, "CONTINUE", true).clicked()
                            {
                                state.go_to(next);
                                cmds.push(OnboardingCommand::StepChanged(next));
                            }
                        }
                    }
                });
            });
        });
    });

    cmds
}

fn render_welcome_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    state: &mut OnboardingState,
    bg_tex: Option<&TextureHandle>,
    logo_tex: Option<&TextureHandle>,
    reduced_motion: bool,
    cmds: &mut Vec<OnboardingCommand>,
) {
    let rect = ui.max_rect();

    // Update subtle pointer parallax without causing idle CPU loops
    if let Some(pos) = ui.ctx().input(|i| i.pointer.hover_pos()) {
        let nx = ((pos.x - rect.center().x) / (rect.width().max(1.0) * 0.5)).clamp(-1.0, 1.0);
        let ny = ((pos.y - rect.center().y) / (rect.height().max(1.0) * 0.5)).clamp(-1.0, 1.0);
        state.timeline.update_parallax(nx, ny, reduced_motion);
    }

    let bg_vals = state.timeline.bg_values(reduced_motion);
    let logo_vals =
        state
            .timeline
            .sample_element(WelcomeTimeline::LOGO_REVEAL, 14.0, 0.96, reduced_motion);
    let wordmark_vals =
        state
            .timeline
            .sample_element(WelcomeTimeline::WORDMARK_REVEAL, 16.0, 1.0, reduced_motion);
    let headline_vals =
        state
            .timeline
            .sample_element(WelcomeTimeline::HEADLINE_REVEAL, 18.0, 1.0, reduced_motion);
    let body_vals =
        state
            .timeline
            .sample_element(WelcomeTimeline::BODY_REVEAL, 12.0, 1.0, reduced_motion);
    let cta_vals =
        state
            .timeline
            .sample_element(WelcomeTimeline::CTA_REVEAL, 14.0, 0.96, reduced_motion);

    // Base warm ivory canvas behind bg fade
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(251, 249, 243));

    // Render bg.png preserving aspect ratio via cover-crop + subtle scale/parallax
    if let Some(bg) = bg_tex {
        let img_size = bg.size_vec2();
        let uv = compute_cover_uv(
            img_size,
            rect.size(),
            bg_vals.scale,
            Vec2::new(state.timeline.parallax_x, state.timeline.parallax_y),
        );
        let tint = Color32::from_white_alpha((bg_vals.opacity * 255.0) as u8);
        ui.painter().image(bg.id(), rect, uv, tint);
    }

    // Restrained left-side readability veil (only where foreground copy sits)
    let veil_rect = Rect::from_min_max(
        rect.min,
        Pos2::new(rect.left() + rect.width() * 0.56, rect.bottom()),
    );
    ui.painter().rect_filled(
        veil_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(251, 249, 243, (150.0 * bg_vals.opacity) as u8),
    );

    // Welcome foreground copy is anchored to the warm cream artwork surface
    let ink_on_art = Color32::from_rgb(30, 30, 30);
    let muted_on_art = Color32::from_rgb(78, 70, 62);
    let terracotta = palette.terracotta;

    let content_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 48.0, rect.top() + 38.0),
        Pos2::new(rect.left() + rect.width() * 0.58, rect.bottom() - 36.0),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
        // Step indicator
        ui.label(
            RichText::new("01 / 05")
                .font(FontId::new(11.0, broad_sans_family()))
                .color(muted_on_art.gamma_multiply(wordmark_vals.opacity)),
        );
        ui.add_space(28.0 + logo_vals.offset_y);

        // Actual AQIRO Logo + Wordmark lockup
        ui.horizontal(|ui| {
            if let Some(tex) = logo_tex {
                let side = 58.0 * logo_vals.scale;
                paint_logo_aspect(ui, tex, side, logo_vals.opacity);
                ui.add_space(16.0);
            }
            ui.vertical(|ui| {
                ui.add_space((wordmark_vals.offset_y - logo_vals.offset_y).max(0.0));
                ui.label(
                    RichText::new("AQIRO")
                        .font(FontId::new(26.0, broad_sans_family()))
                        .color(ink_on_art.gamma_multiply(wordmark_vals.opacity)),
                );
                ui.label(
                    RichText::new("WINDOWS PRODUCTIVITY LAUNCHER")
                        .font(FontId::new(10.5, mono_family()))
                        .color(terracotta.gamma_multiply(wordmark_vals.opacity)),
                );
            });
        });

        ui.add_space(34.0 + headline_vals.offset_y);

        // Monumental Editorial Headline (Instrument Serif + Italic)
        ui.label(
            RichText::new("Everything,")
                .font(FontId::new(56.0, serif_family()))
                .color(ink_on_art.gamma_multiply(headline_vals.opacity)),
        );
        ui.add_space(-6.0);
        ui.label(
            RichText::new("one search away.")
                .font(FontId::new(56.0, serif_italic_family()))
                .color(ink_on_art.gamma_multiply(headline_vals.opacity)),
        );

        ui.add_space(18.0 + body_vals.offset_y);
        ui.set_max_width(430.0);
        ui.label(
            RichText::new("Your applications, files, documents and commands. All within reach.")
                .font(FontId::new(13.5, mono_family()))
                .color(muted_on_art.gamma_multiply(body_vals.opacity)),
        );

        ui.add_space(30.0 + cta_vals.offset_y);

        // Primary & Secondary Capsules (never disabled by animation!)
        ui.horizontal(|ui| {
            let primary_btn = egui::Button::new(
                RichText::new("GET STARTED")
                    .font(FontId::new(12.0, mono_medium_family()))
                    .color(Color32::WHITE.gamma_multiply(cta_vals.opacity.max(0.2))),
            )
            .fill(ink_on_art.gamma_multiply(cta_vals.opacity.max(0.2)))
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(20))
            .min_size(Vec2::new(146.0 * cta_vals.scale, 40.0 * cta_vals.scale));

            if ui.add(primary_btn).clicked() {
                state.go_to(OnboardingStep::Startup);
                cmds.push(OnboardingCommand::StepChanged(OnboardingStep::Startup));
            }

            ui.add_space(10.0);

            let explore_label = if state.explore_open {
                "CLOSE OVERVIEW"
            } else {
                "EXPLORE FEATURES"
            };
            let secondary_btn = egui::Button::new(
                RichText::new(explore_label)
                    .font(FontId::new(11.5, mono_medium_family()))
                    .color(ink_on_art.gamma_multiply(cta_vals.opacity.max(0.2))),
            )
            .fill(Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                (230.0 * cta_vals.opacity.max(0.2)) as u8,
            ))
            .stroke(Stroke::new(
                1.0,
                ink_on_art.gamma_multiply(cta_vals.opacity.max(0.2)),
            ))
            .corner_radius(CornerRadius::same(20))
            .min_size(Vec2::new(152.0, 40.0));

            if ui.add(secondary_btn).clicked() {
                state.explore_open = !state.explore_open;
            }
        });
    });

    // Interactive Explore Features editorial drawer (on right side of bg.png when toggled)
    if state.explore_open {
        let drawer_rect = Rect::from_min_max(
            Pos2::new(rect.left() + rect.width() * 0.56, rect.top() + 36.0),
            Pos2::new(rect.right() - 32.0, rect.bottom() - 36.0),
        );
        ui.painter().rect(
            drawer_rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(251, 249, 243, 244),
            Stroke::new(1.0, ink_on_art),
            egui::StrokeKind::Inside,
        );
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(drawer_rect.shrink(22.0)),
            |ui| {
                ui.label(
                    RichText::new("Inside AQIRO")
                        .font(FontId::new(28.0, serif_family()))
                        .color(ink_on_art),
                );
                ui.add_space(8.0);
                draw_hairline(ui, ink_on_art);
                ui.add_space(10.0);

                for (num, title, desc) in [
                    (
                        "01",
                        "Applications & Files",
                        "Instant fuzzy + Tantivy indexed search with live filesystem updates.",
                    ),
                    (
                        "02",
                        "Boolean & Filter Syntax",
                        "Combine ext:, size:, modified:, path:, AND, OR, and exclusions.",
                    ),
                    (
                        "03",
                        "Keyboard-First Actions",
                        "Open, reveal in Explorer, copy paths, or launch elevated.",
                    ),
                    (
                        "04",
                        "Offline & Private",
                        "All indexing, ranking, and history remain strictly on your device.",
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(num)
                                .font(FontId::new(12.0, broad_sans_family()))
                                .color(terracotta),
                        );
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(title)
                                    .font(FontId::new(13.0, mono_medium_family()))
                                    .color(ink_on_art),
                            );
                            ui.label(
                                RichText::new(desc)
                                    .font(FontId::new(11.5, mono_family()))
                                    .color(muted_on_art),
                            );
                        });
                    });
                    ui.add_space(10.0);
                }
            },
        );
    }
}

fn render_startup_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    logo_tex: Option<&TextureHandle>,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        let total_w = (ui.available_width() - 28.0).max(400.0);
        let left_w = (total_w * 0.56).max(280.0);

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("Would you like AQIRO to start when you sign in?")
                        .font(FontId::new(34.0, serif_family()))
                        .color(palette.ink),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "Keep AQIRO ready whenever you need it. Launch your universal search instantly without opening it manually.",
                    )
                    .font(FontId::new(12.5, mono_family()))
                    .color(palette.ink_muted),
                );
                ui.add_space(20.0);

                ui.label(
                    RichText::new("START AQIRO AT LOGIN")
                        .font(FontId::new(11.0, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                ui.add_space(8.0);

                // Explicit two-choice selector (never color alone; clear text & border)
                for (enabled_choice, title, subtitle) in [
                    (
                        true,
                        "Enabled — Start automatically at login",
                        "Registers AQIRO for background launch on sign-in.",
                    ),
                    (
                        false,
                        "Disabled — Launch manually only",
                        "No startup registration entry is created.",
                    ),
                ] {
                    let active = config.behavior.start_on_login == enabled_choice;
                    let fill = if active {
                        palette.capsule_bg
                    } else {
                        palette.capsule_alt_bg
                    };
                    let fg = if active {
                        palette.capsule_ink
                    } else {
                        palette.ink
                    };
                    let sub_fg = if active {
                        palette.closing_muted
                    } else {
                        palette.ink_muted
                    };
                    let stroke = if active {
                        Stroke::new(1.5, palette.terracotta)
                    } else {
                        palette.hairline_stroke()
                    };

                    let frame = egui::Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::ZERO)
                        .inner_margin(Margin::same(14));

                    let resp = frame
                        .show(ui, |ui| {
                            ui.set_min_width((left_w - 24.0).max(240.0));
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .font(FontId::new(12.5, mono_medium_family()))
                                            .color(fg),
                                    );
                                    ui.label(
                                        RichText::new(subtitle)
                                            .font(FontId::new(11.0, mono_family()))
                                            .color(sub_fg),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(if active { "SELECTED" } else { "SELECT" })
                                            .font(FontId::new(10.0, broad_sans_family()))
                                            .color(if active {
                                                palette.terracotta
                                            } else {
                                                palette.ink_muted
                                            }),
                                    );
                                });
                            });
                        })
                        .response
                        .interact(egui::Sense::click());

                    if resp.clicked() {
                        config.behavior.start_on_login = enabled_choice;
                        cmds.push(OnboardingCommand::SetStartupEnabled(enabled_choice));
                    }
                    ui.add_space(8.0);
                }

                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "When enabled, AQIRO runs quietly in the background after you sign in to Windows.",
                    )
                    .font(FontId::new(11.5, mono_family()))
                    .color(palette.ink_muted),
                );

                if let Some((ok, msg)) = &state.startup_feedback {
                    ui.add_space(10.0);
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
            },
        );

        ui.add_space(24.0);

        // Right-hand Windows startup preview composition
        let right_w = (ui.available_width() - 28.0).max(220.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.add_space(18.0);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_min_width((right_w - 44.0).max(180.0));
                        ui.label(
                            RichText::new("STARTUP PREVIEW")
                                .font(FontId::new(10.5, broad_sans_family()))
                                .color(palette.ink_muted),
                        );
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if let Some(tex) = logo_tex {
                                paint_logo_aspect(ui, tex, 48.0, 1.0);
                                ui.add_space(14.0);
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("AQIRO")
                                        .font(FontId::new(22.0, serif_family()))
                                        .color(palette.ink),
                                );
                                ui.label(
                                    RichText::new(if config.behavior.start_on_login {
                                        "Ready in background at sign-in"
                                    } else {
                                        "Manual launch mode"
                                    })
                                    .font(FontId::new(11.5, mono_family()))
                                    .color(palette.ink_muted),
                                );
                            });
                        });
                        ui.add_space(16.0);
                        draw_hairline(ui, palette.rule);
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("SHORTCUT")
                                    .font(FontId::new(10.5, broad_sans_family()))
                                    .color(palette.ink_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(config.hotkeys.toggle_launcher.to_ascii_uppercase())
                                        .font(FontId::new(11.5, mono_medium_family()))
                                        .color(palette.terracotta),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("STATUS")
                                    .font(FontId::new(10.5, broad_sans_family()))
                                    .color(palette.ink_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(if config.behavior.start_on_login {
                                        "ENABLED"
                                    } else {
                                        "DISABLED"
                                    })
                                    .font(FontId::new(11.5, mono_medium_family()))
                                    .color(palette.ink),
                                );
                            });
                        });
                    });
            },
        );
    });
}

fn render_search_scope_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 28.0).max(320.0));
            ui.add_space(10.0);
            ui.label(
                RichText::new("Everything you need, indexed.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Choose where AQIRO should look. You stay in control of what gets indexed.",
                )
                .font(FontId::new(12.5, mono_family()))
                .color(palette.ink_muted),
            );
            ui.add_space(16.0);

            // Supported providers (honest toggles; unimplemented ones clearly marked upcoming)
            ui.columns(2, |cols| {
                cols[0].label(
                    RichText::new("SEARCH PROVIDERS")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                cols[0].add_space(8.0);
                if cols[0]
                    .checkbox(
                        &mut config.search.enable_app_provider,
                        "Applications (Start Menu / Desktop apps)",
                    )
                    .changed()
                {
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[0].add_space(4.0);
                if cols[0]
                    .checkbox(
                        &mut config.search.enable_file_provider,
                        "Files, Folders, Docs, Images & Dev filenames",
                    )
                    .changed()
                {
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[0].add_space(8.0);
                cols[0].label(
                    RichText::new("Planned in upcoming milestones:")
                        .font(FontId::new(11.0, mono_medium_family()))
                        .color(palette.ink_muted),
                );
                cols[0].label(
                    RichText::new("  Document full-text & OCR (Milestone 3)\n  Clipboard history (Milestone 4)")
                        .font(FontId::new(11.0, mono_family()))
                        .color(palette.ink_muted),
                );

                cols[1].label(
                    RichText::new("INDEXED LOCATIONS (OPT-IN)")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                cols[1].add_space(8.0);
                let mut remove_idx = None;
                for (idx, dir) in config.search.indexed_directories.iter().enumerate() {
                    cols[1].horizontal(|ui| {
                        ui.label(
                            RichText::new(dir.display().to_string())
                                .font(FontId::new(11.5, mono_family()))
                                .color(palette.ink),
                        );
                        if render_small_capsule(ui, palette, "REMOVE").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                }
                if let Some(idx) = remove_idx {
                    config.search.indexed_directories.remove(idx);
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[1].add_space(6.0);
                cols[1].horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.custom_folder_input)
                            .hint_text("Add custom folder path...")
                            .font(FontId::new(11.5, mono_family()))
                            .desired_width(210.0),
                    );
                    if render_small_capsule(ui, palette, "ADD").clicked() {
                        let p = PathBuf::from(state.custom_folder_input.trim());
                        if !state.custom_folder_input.trim().is_empty()
                            && !config.search.indexed_directories.contains(&p)
                        {
                            config.search.indexed_directories.push(p);
                            state.custom_folder_input.clear();
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                    }
                });

                cols[1].add_space(10.0);
                cols[1].label(
                    RichText::new("EXCLUDED FOLDER NAMES")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                cols[1].add_space(4.0);
                cols[1].horizontal_wrapped(|ui| {
                    let mut rm_ex = None;
                    for (idx, ex) in config.search.excluded_directories.iter().enumerate() {
                        if render_small_capsule(ui, palette, &format!("{ex} x")).clicked() {
                            rm_ex = Some(idx);
                        }
                    }
                    if let Some(idx) = rm_ex {
                        config.search.excluded_directories.remove(idx);
                        cmds.push(OnboardingCommand::SaveProgress);
                    }
                });
                cols[1].add_space(4.0);
                cols[1].horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.exclude_folder_input)
                            .hint_text("Exclude folder name...")
                            .font(FontId::new(11.5, mono_family()))
                            .desired_width(180.0),
                    );
                    if render_small_capsule(ui, palette, "EXCLUDE").clicked() {
                        let trimmed = state.exclude_folder_input.trim().to_string();
                        if !trimmed.is_empty()
                            && !config.search.excluded_directories.contains(&trimmed)
                        {
                            config.search.excluded_directories.push(trimmed);
                            state.exclude_folder_input.clear();
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                    }
                });
            });

            ui.add_space(16.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Your searches and indexed content stay on your device. Indexing begins only after you click Launch AQIRO.",
                )
                .font(FontId::new(11.5, mono_medium_family()))
                .color(palette.terracotta),
            );
        });
    });
}

fn render_personalize_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    hotkey_status_detail: &str,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 28.0).max(320.0));
            ui.add_space(10.0);
            ui.label(
                RichText::new("Make AQIRO yours.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(16.0);

            ui.label(
                RichText::new("APPEARANCE THEME")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                for (mode, title, preview_bg, preview_ink) in [
                    (
                        ThemeMode::System,
                        "System default",
                        palette.parchment,
                        palette.ink,
                    ),
                    (
                        ThemeMode::Light,
                        "Warm Ivory (Light)",
                        Color32::from_rgb(251, 249, 243),
                        Color32::from_rgb(30, 30, 30),
                    ),
                    (
                        ThemeMode::Dark,
                        "Charcoal (Dark)",
                        Color32::from_rgb(30, 30, 30),
                        Color32::from_rgb(251, 249, 243),
                    ),
                ] {
                    let selected = config.appearance.theme == mode;
                    let stroke = if selected {
                        Stroke::new(1.5, palette.terracotta)
                    } else {
                        palette.hairline_stroke()
                    };
                    let resp = egui::Frame::new()
                        .fill(preview_bg)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::ZERO)
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_min_width(210.0);
                            ui.label(
                                RichText::new("Aa")
                                    .font(FontId::new(26.0, serif_family()))
                                    .color(preview_ink),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(title)
                                    .font(FontId::new(12.0, mono_medium_family()))
                                    .color(preview_ink),
                            );
                            ui.label(
                                RichText::new(if selected { "ACTIVE" } else { "SELECT" })
                                    .font(FontId::new(10.0, broad_sans_family()))
                                    .color(if selected {
                                        palette.terracotta
                                    } else {
                                        preview_ink
                                    }),
                            );
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        config.appearance.theme = mode;
                        cmds.push(OnboardingCommand::ThemeChanged);
                    }
                    ui.add_space(10.0);
                }
            });

            ui.add_space(20.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(16.0);

            ui.label(
                RichText::new("GLOBAL KEYBOARD SHORTCUT")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(if state.capturing_shortcut {
                        Stroke::new(1.5, palette.terracotta)
                    } else {
                        palette.hairline_stroke()
                    })
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        let txt = if state.capturing_shortcut {
                            "Press modifier + key (Esc to cancel)...".to_string()
                        } else {
                            config.hotkeys.toggle_launcher.to_ascii_uppercase()
                        };
                        ui.label(
                            RichText::new(txt)
                                .font(FontId::new(13.0, mono_medium_family()))
                                .color(palette.ink),
                        );
                    });

                ui.add_space(10.0);
                if render_small_capsule(
                    ui,
                    palette,
                    if state.capturing_shortcut {
                        "CANCEL"
                    } else {
                        "CHANGE SHORTCUT"
                    },
                )
                .clicked()
                {
                    state.capturing_shortcut = !state.capturing_shortcut;
                }
                ui.add_space(6.0);
                if render_small_capsule(ui, palette, "RESTORE DEFAULT").clicked() {
                    state.capturing_shortcut = false;
                    cmds.push(OnboardingCommand::RestoreDefaultHotkey);
                }
            });

            ui.add_space(8.0);
            if let Some((ok, msg)) = &state.shortcut_feedback {
                ui.label(
                    RichText::new(msg)
                        .font(FontId::new(11.5, mono_medium_family()))
                        .color(if *ok {
                            palette.terracotta
                        } else {
                            palette.danger
                        }),
                );
            } else {
                ui.label(
                    RichText::new(hotkey_status_detail)
                        .font(FontId::new(11.5, mono_family()))
                        .color(palette.ink_muted),
                );
            }
        });
    });
}

fn render_ready_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &AppConfig,
    logo_tex: Option<&TextureHandle>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        let total_w = (ui.available_width() - 28.0).max(400.0);
        let left_w = (total_w * 0.56).max(280.0);

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("Everything is within reach.")
                        .font(FontId::new(38.0, serif_family()))
                        .color(palette.ink),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Your desktop is ready for a simpler way to find things.")
                        .font(FontId::new(13.0, mono_family()))
                        .color(palette.ink_muted),
                );

                ui.add_space(22.0);
                draw_hairline(ui, palette.rule);
                ui.add_space(14.0);

                // Configuration summary rows
                let startup_val = if config.behavior.start_on_login {
                    "Enabled at login"
                } else {
                    "Manual launch"
                };
                let mut active_providers = Vec::new();
                if config.search.enable_app_provider {
                    active_providers.push("Applications");
                }
                if config.search.enable_file_provider {
                    active_providers.push("Files & Folders");
                }
                let prov_summary = if active_providers.is_empty() {
                    "None selected".to_string()
                } else {
                    active_providers.join(", ")
                };

                for (k, v) in [
                    ("SHORTCUT", config.hotkeys.toggle_launcher.as_str()),
                    ("STARTUP", startup_val),
                    ("PROVIDERS", prov_summary.as_str()),
                    (
                        "INDEXED FOLDERS",
                        &format!("{} directories", config.search.indexed_directories.len()),
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(k)
                                .font(FontId::new(10.5, broad_sans_family()))
                                .color(palette.ink_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(v)
                                    .font(FontId::new(12.0, mono_medium_family()))
                                    .color(palette.ink),
                            );
                        });
                    });
                    ui.add_space(8.0);
                }

                ui.add_space(14.0);
                // Compact visual preview of the AQIRO launcher bar
                egui::Frame::new()
                    .fill(palette.capsule_alt_bg)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_min_width((left_w - 32.0).max(220.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("AQIRO")
                                    .font(FontId::new(16.0, serif_family()))
                                    .color(palette.ink),
                            );
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new("Everything, one search away...")
                                    .font(FontId::new(12.0, mono_family()))
                                    .color(palette.ink_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(
                                        config.hotkeys.toggle_launcher.to_ascii_uppercase(),
                                    )
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.terracotta),
                                );
                            });
                        });
                    });
            },
        );

        ui.add_space(24.0);

        // Windows Application Identity Preview Tile (uses actual .ico artwork)
        let right_w = (ui.available_width() - 28.0).max(220.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.add_space(18.0);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_min_width((right_w - 44.0).max(180.0));
                        ui.label(
                            RichText::new("APPLICATION IDENTITY")
                                .font(FontId::new(10.5, broad_sans_family()))
                                .color(palette.ink_muted),
                        );
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if let Some(tex) = logo_tex {
                                paint_logo_aspect(ui, tex, 62.0, 1.0);
                                ui.add_space(16.0);
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("AQIRO.exe")
                                        .font(FontId::new(18.0, mono_medium_family()))
                                        .color(palette.ink),
                                );
                                ui.label(
                                    RichText::new("Windows application")
                                        .font(FontId::new(12.0, mono_family()))
                                        .color(palette.ink_muted),
                                );
                                ui.label(
                                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                        .font(FontId::new(11.0, mono_family()))
                                        .color(palette.terracotta),
                                );
                            });
                        });
                    });
            },
        );
    });
}

fn capture_hotkey_from_input(ctx: &egui::Context) -> Option<Option<String>> {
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
        if i.modifiers.mac_cmd || i.modifiers.command && !i.modifiers.ctrl {
            mods.push("Super");
        }
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } = ev
                && let Some(kname) = key_to_hotkey_token(*key)
            {
                if mods.is_empty() {
                    return Some(Some(kname.to_string()));
                }
                mods.push(kname);
                return Some(Some(mods.join("+")));
            }
        }
        None
    })
}

fn key_to_hotkey_token(key: Key) -> Option<&'static str> {
    Some(match key {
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

fn compute_cover_uv(image_size: Vec2, container_size: Vec2, scale: f32, parallax_px: Vec2) -> Rect {
    let img_aspect = (image_size.x / image_size.y.max(1.0)).max(0.01);
    let box_aspect = (container_size.x / container_size.y.max(1.0)).max(0.01);

    let (mut u_span, mut v_span) = if box_aspect > img_aspect {
        (1.0, img_aspect / box_aspect)
    } else {
        (box_aspect / img_aspect, 1.0)
    };

    let s = scale.max(1.0);
    u_span /= s;
    v_span /= s;

    let du = (parallax_px.x / container_size.x.max(1.0)) * 0.5;
    let dv = (parallax_px.y / container_size.y.max(1.0)) * 0.5;

    let u_min = ((1.0 - u_span) * 0.5 + du).clamp(0.0, 1.0 - u_span);
    let v_min = ((1.0 - v_span) * 0.5 + dv).clamp(0.0, 1.0 - v_span);

    Rect::from_min_max(
        Pos2::new(u_min, v_min),
        Pos2::new(u_min + u_span, v_min + v_span),
    )
}

fn paint_logo_aspect(ui: &mut egui::Ui, tex: &TextureHandle, max_side: f32, opacity: f32) {
    let sz = tex.size_vec2();
    let ratio = (sz.x / sz.y.max(1.0)).max(0.1);
    let draw_size = if ratio >= 1.0 {
        Vec2::new(max_side, max_side / ratio)
    } else {
        Vec2::new(max_side * ratio, max_side)
    };
    let (rect, _) = ui.allocate_exact_size(draw_size, egui::Sense::hover());
    ui.painter().image(
        tex.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::from_white_alpha((opacity.clamp(0.0, 1.0) * 255.0) as u8),
    );
}

fn render_closing_capsule(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    label: &str,
    primary: bool,
) -> egui::Response {
    let (fill, fg, stroke) = if primary {
        (palette.closing_ink, palette.closing_bg, Stroke::NONE)
    } else {
        (
            Color32::TRANSPARENT,
            palette.closing_ink,
            Stroke::new(1.0, palette.closing_muted),
        )
    };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(FontId::new(11.0, mono_medium_family()))
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(96.0, 34.0)),
    )
}

fn render_small_capsule(ui: &mut egui::Ui, palette: &ThemePalette, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(FontId::new(10.5, mono_medium_family()))
                .color(palette.capsule_alt_ink),
        )
        .fill(palette.capsule_alt_bg)
        .stroke(palette.hairline_stroke())
        .corner_radius(palette.capsule_radius)
        .min_size(Vec2::new(56.0, 26.0)),
    )
}

fn draw_hairline(ui: &mut egui::Ui, color: Color32) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [rect.left_top(), Pos2::new(rect.right(), rect.top())],
        Stroke::new(1.0, color),
    );
}
