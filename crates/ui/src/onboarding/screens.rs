use crate::ai_state::{AiRuntimeUiState, SecretUiState};
use crate::assets::BrandAssets;
use crate::fonts::{
    broad_sans_family, mono_family, mono_medium_family, serif_family, serif_italic_family,
};
use crate::onboarding::motion::{ScreenTransition, WelcomeTimeline};
use crate::theme::ThemePalette;
use crate::views::settings::capture_shortcut_from_input;
use crate::views::theme_studio::{ThemeCardAction, render_theme_card_preview};
use aqiro_core::{AiProviderKind, AppConfig, SearchMode, ThemeMode, WebSearchEngine};
use aqiro_theme::{ThemeManager, ThemeRegistry};
use egui::{
    Align, Color32, CornerRadius, FontId, Key, Layout, Margin, Pos2, Rect, RichText, Stroke,
    TextureHandle, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingStep {
    Welcome = 0,
    Startup = 1,
    SearchScope = 2,
    SearchEngine = 3,
    AiSetup = 4,
    WebGrounding = 5,
    SearchModes = 6,
    Personalize = 7,
    Updates = 8,
    Ready = 9,
}

impl OnboardingStep {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Welcome,
            1 => Self::Startup,
            2 => Self::SearchScope,
            3 => Self::SearchEngine,
            4 => Self::AiSetup,
            5 => Self::WebGrounding,
            6 => Self::SearchModes,
            7 => Self::Personalize,
            8 => Self::Updates,
            _ => Self::Ready,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn number_label(self) -> &'static str {
        match self {
            Self::Welcome => "01 / 10",
            Self::Startup => "02 / 10",
            Self::SearchScope => "03 / 10",
            Self::SearchEngine => "04 / 10",
            Self::AiSetup => "05 / 10",
            Self::WebGrounding => "06 / 10",
            Self::SearchModes => "07 / 10",
            Self::Personalize => "08 / 10",
            Self::Updates => "09 / 10",
            Self::Ready => "10 / 10",
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Startup),
            Self::Startup => Some(Self::SearchScope),
            Self::SearchScope => Some(Self::SearchEngine),
            Self::SearchEngine => Some(Self::AiSetup),
            Self::AiSetup => Some(Self::WebGrounding),
            Self::WebGrounding => Some(Self::SearchModes),
            Self::SearchModes => Some(Self::Personalize),
            Self::Personalize => Some(Self::Updates),
            Self::Updates => Some(Self::Ready),
            Self::Ready => None,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            Self::Welcome => None,
            Self::Startup => Some(Self::Welcome),
            Self::SearchScope => Some(Self::Startup),
            Self::SearchEngine => Some(Self::SearchScope),
            Self::AiSetup => Some(Self::SearchEngine),
            Self::WebGrounding => Some(Self::AiSetup),
            Self::SearchModes => Some(Self::WebGrounding),
            Self::Personalize => Some(Self::SearchModes),
            Self::Updates => Some(Self::Personalize),
            Self::Ready => Some(Self::Updates),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingShortcutTarget {
    Launcher,
    NextMode,
    PrevMode,
    Intelli,
}

pub enum OnboardingCommand {
    StepChanged(OnboardingStep),
    SetStartupEnabled(bool),
    ApplyHotkey(String),
    ApplyIntelliShortcut(String),
    RestoreDefaultHotkey,
    ApplyModeShortcuts {
        next_mode: String,
        prev_mode: String,
    },
    RestoreDefaultModeShortcuts,
    SaveGroqKey(String),
    TestGroqConnection,
    SwitchAiProvider(AiProviderKind),
    TestOllamaConnection,
    RefreshAiModels(AiProviderKind),
    SaveSerpApiKey(String),
    TestSerpApiConnection,
    OpenUrl(String),
    BrowseIntelliFolder,
    BrowseSearchFolder,
    BrowseExcludeFolder,
    SelectTheme(String),
    PreviewTheme(Option<String>),
    ToggleAdaptive(bool),
    ThemeChanged,
    SaveProgress,
    CompleteOnboarding,
}

pub struct OnboardingState {
    pub step: OnboardingStep,
    pub timeline: WelcomeTimeline,
    pub transition: Option<ScreenTransition>,
    pub explore_open: bool,
    pub capturing_target: Option<OnboardingShortcutTarget>,
    pub startup_feedback: Option<(bool, String)>,
    pub shortcut_feedback: Option<(bool, String)>,
    pub mode_shortcut_feedback: Option<(bool, String)>,
    pub custom_folder_input: String,
    pub custom_intelli_folder_input: String,
    pub exclude_folder_input: String,
    pub preview_theme_id: Option<String>,
}

impl OnboardingState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            step: OnboardingStep::from_u8(config.onboarding.last_completed_step),
            timeline: WelcomeTimeline::new(),
            transition: None,
            explore_open: false,
            capturing_target: None,
            startup_feedback: None,
            shortcut_feedback: None,
            mode_shortcut_feedback: None,
            custom_folder_input: String::new(),
            custom_intelli_folder_input: String::new(),
            exclude_folder_input: String::new(),
            preview_theme_id: None,
        }
    }

    pub fn go_to(&mut self, next: OnboardingStep) {
        let dir = if next.index() >= self.step.index() {
            1.0
        } else {
            -1.0
        };
        self.step = next;
        self.capturing_target = None;
        self.explore_open = false;
        self.transition = Some(ScreenTransition::new(dir));
        if next == OnboardingStep::Welcome {
            self.timeline.reset();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_onboarding_view(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    assets: &mut BrandAssets,
    reduced_motion: bool,
    hotkey_status_detail: &str,
    secrets_ui: &mut SecretUiState,
    ai_state: &AiRuntimeUiState,
    theme_registry: &ThemeRegistry,
    system_is_dark: bool,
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
    if let Some(target) = state.capturing_target {
        if let Some(captured) = capture_shortcut_from_input(&ctx) {
            state.capturing_target = None;
            if let Some(spec) = captured {
                match target {
                    OnboardingShortcutTarget::Launcher => {
                        cmds.push(OnboardingCommand::ApplyHotkey(spec));
                    }
                    OnboardingShortcutTarget::NextMode => {
                        cmds.push(OnboardingCommand::ApplyModeShortcuts {
                            next_mode: spec,
                            prev_mode: config.hotkeys.prev_mode.clone(),
                        });
                    }
                    OnboardingShortcutTarget::PrevMode => {
                        cmds.push(OnboardingCommand::ApplyModeShortcuts {
                            next_mode: config.hotkeys.next_mode.clone(),
                            prev_mode: spec,
                        });
                    }
                    OnboardingShortcutTarget::Intelli => {
                        cmds.push(OnboardingCommand::ApplyIntelliShortcut(spec));
                    }
                }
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
    let frac = f32::from(state.step.index() + 1) / 10.0;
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
                OnboardingStep::SearchEngine => {
                    render_search_engine_screen(ui, palette, config, assets, &ctx, &mut cmds);
                }
                OnboardingStep::AiSetup => {
                    render_ai_setup_screen(ui, palette, config, secrets_ui, ai_state, &mut cmds);
                }
                OnboardingStep::WebGrounding => {
                    render_web_grounding_screen(ui, palette, config, secrets_ui, &mut cmds);
                }
                OnboardingStep::SearchModes => {
                    render_search_modes_screen(ui, palette, config, state, &mut cmds);
                }
                OnboardingStep::Personalize => {
                    render_personalize_screen(
                        ui,
                        palette,
                        config,
                        state,
                        hotkey_status_detail,
                        theme_registry,
                        system_is_dark,
                        &mut cmds,
                    );
                }
                OnboardingStep::Updates => {
                    render_updates_screen(ui, palette, config, &mut cmds);
                }
                OnboardingStep::Ready => {
                    render_ready_screen(
                        ui,
                        palette,
                        config,
                        secrets_ui,
                        theme_registry,
                        logo_tex.as_ref(),
                    );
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
                        OnboardingStep::SearchScope
                        | OnboardingStep::SearchEngine
                        | OnboardingStep::AiSetup
                        | OnboardingStep::WebGrounding
                        | OnboardingStep::SearchModes
                        | OnboardingStep::Personalize
                        | OnboardingStep::Updates => {
                            if let Some(next) = state.step.next() {
                                if render_closing_capsule(ui, palette, "CONTINUE", true).clicked() {
                                    state.go_to(next);
                                    cmds.push(OnboardingCommand::StepChanged(next));
                                }
                                ui.add_space(10.0);
                                if render_closing_capsule(ui, palette, "SKIP FOR NOW", false)
                                    .clicked()
                                {
                                    if state.step == OnboardingStep::Updates {
                                        config.updates.automatic_downloads = false;
                                        cmds.push(OnboardingCommand::SaveProgress);
                                    }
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
                                        .color(palette.accent_ink),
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
                cols[0].add_space(12.0);
                cols[0].label(
                    RichText::new("INTELLI SEARCH FOLDERS (OCR & SEMANTIC)")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                cols[0].add_space(4.0);
                if cols[0]
                    .checkbox(
                        &mut config.intelli.enabled,
                        "Enable Intelli Search (OCR, PDFs & semantic content)",
                    )
                    .changed()
                {
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[0].add(
                    egui::Label::new(
                        RichText::new(
                            "Select only folders that need content/OCR search to keep RAM very low (~100–150 MB).",
                        )
                        .font(FontId::new(10.5, mono_family()))
                        .color(palette.ink_muted),
                    )
                    .wrap(),
                );
                cols[0].add_space(6.0);
                let mut rm_intelli = None;
                for (idx, dir) in config.intelli.indexed_directories.iter().enumerate() {
                    cols[0].horizontal(|ui| {
                        ui.label(
                            RichText::new(dir.display().to_string())
                                .font(FontId::new(11.0, mono_family()))
                                .color(palette.ink),
                        );
                        if render_small_capsule(ui, palette, "REMOVE").clicked() {
                            rm_intelli = Some(idx);
                        }
                    });
                }
                if let Some(idx) = rm_intelli {
                    config.intelli.indexed_directories.remove(idx);
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[0].horizontal_wrapped(|ui| {
                    for (label, path) in aqiro_core::suggested_intelli_folders() {
                        if !config.intelli.indexed_directories.contains(&path)
                            && render_small_capsule(ui, palette, &format!("+ {label}")).clicked()
                        {
                            config.intelli.indexed_directories.push(path);
                            config.intelli.enabled = true;
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                    }
                    if render_small_capsule(ui, palette, "BROWSE...").clicked() {
                        cmds.push(OnboardingCommand::BrowseIntelliFolder);
                    }
                });
                cols[0].add_space(4.0);
                cols[0].horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.custom_intelli_folder_input)
                            .hint_text("Add OCR/semantic folder path...")
                            .font(FontId::new(11.5, mono_family()))
                            .desired_width(210.0),
                    );
                    if render_small_capsule(ui, palette, "ADD").clicked()
                        && let Some(p) =
                            aqiro_core::normalize_folder_input(&state.custom_intelli_folder_input)
                    {
                        if !config.intelli.indexed_directories.contains(&p) {
                            config.intelli.indexed_directories.push(p);
                            config.intelli.enabled = true;
                        }
                        state.custom_intelli_folder_input.clear();
                        cmds.push(OnboardingCommand::SaveProgress);
                    }
                });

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
                    let path_resp = ui.add(
                        egui::TextEdit::singleline(&mut state.custom_folder_input)
                            .hint_text("Add custom folder path...")
                            .font(FontId::new(11.5, mono_family()))
                            .desired_width(210.0),
                    );
                    let enter_add = path_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter_add {
                        if let Some(path) = aqiro_core::normalize_folder_input(&state.custom_folder_input) {
                            if !config.search.indexed_directories.contains(&path) {
                                config.search.indexed_directories.push(path);
                            }
                            state.custom_folder_input.clear();
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                    } else if render_small_capsule(ui, palette, "ADD").clicked() {
                        cmds.push(OnboardingCommand::BrowseSearchFolder);
                    }
                });

                cols[1].add_space(10.0);
                cols[1].label(
                    RichText::new("EXCLUDED FOLDER NAMES & LOCATIONS")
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
                let mut rm_excluded_path = None;
                for (idx, path) in config.search.excluded_paths.iter().enumerate() {
                    cols[1].horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.display().to_string())
                                    .font(FontId::new(10.5, mono_family()))
                                    .color(palette.ink),
                            )
                            .wrap(),
                        );
                        if render_small_capsule(ui, palette, "REMOVE").clicked() {
                            rm_excluded_path = Some(idx);
                        }
                    });
                }
                if let Some(idx) = rm_excluded_path {
                    config.search.excluded_paths.remove(idx);
                    cmds.push(OnboardingCommand::SaveProgress);
                }
                cols[1].add_space(4.0);
                cols[1].horizontal(|ui| {
                    let name_resp = ui.add(
                        egui::TextEdit::singleline(&mut state.exclude_folder_input)
                            .hint_text("Exclude folder name...")
                            .font(FontId::new(11.5, mono_family()))
                            .desired_width(180.0),
                    );
                    let enter_exclude = name_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter_exclude {
                        let trimmed = state.exclude_folder_input.trim().to_string();
                        if !trimmed.is_empty()
                            && !config.search.excluded_directories.contains(&trimmed)
                        {
                            config.search.excluded_directories.push(trimmed);
                            state.exclude_folder_input.clear();
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                    }
                    if render_small_capsule(ui, palette, "EXCLUDE").clicked() {
                        cmds.push(OnboardingCommand::BrowseExcludeFolder);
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
                .color(palette.accent_ink),
            );
        });
    });
}

fn render_search_engine_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    assets: &mut BrandAssets,
    ctx: &egui::Context,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 28.0).max(320.0));
            ui.add_space(10.0);
            ui.label(
                RichText::new("Your web, your choice.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Choose your default search engine for Web Search Mode. You can switch providers at any time inside AQIRO.",
                )
                .font(FontId::new(12.5, mono_family()))
                .color(palette.ink_muted),
            );
            ui.add_space(18.0);

            ui.label(
                RichText::new("DEFAULT WEB SEARCH ENGINE")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                for engine in WebSearchEngine::ALL {
                    let selected = config.web_search.default_engine == engine;
                    let tex = assets.search_engine_texture(ctx, engine).cloned();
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
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_min_width(178.0);
                            ui.horizontal(|ui| {
                                if let Some(t) = &tex {
                                    ui.add(
                                        egui::Image::new(t)
                                            .fit_to_exact_size(Vec2::splat(24.0)),
                                    );
                                    ui.add_space(8.0);
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(engine.display_name())
                                            .font(FontId::new(13.0, mono_medium_family()))
                                            .color(palette.ink),
                                    );
                                    ui.label(
                                        RichText::new(if selected { "DEFAULT" } else { "SELECT" })
                                            .font(FontId::new(10.0, broad_sans_family()))
                                            .color(if selected {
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
                        config.web_search.set_default_engine(engine);
                        cmds.push(OnboardingCommand::SaveProgress);
                    }
                    ui.add_space(8.0);
                }
            });

            ui.add_space(18.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(14.0);

            ui.label(
                RichText::new("ENABLED PROVIDERS IN SEARCH ENGINE DROPDOWN")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for engine in WebSearchEngine::ALL {
                    let mut enabled = config.web_search.is_enabled(engine);
                    let only_one = config.web_search.enabled_engines.len() <= 1 && enabled;
                    if ui
                        .add_enabled(
                            !only_one,
                            egui::Checkbox::new(&mut enabled, engine.display_name()),
                        )
                        .changed()
                    {
                        config.web_search.toggle_engine(engine, enabled);
                        cmds.push(OnboardingCommand::SaveProgress);
                    }
                    ui.add_space(12.0);
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new(
                    "Pressing Enter in Search Engine Mode opens results directly in your default web browser.",
                )
                .font(FontId::new(11.5, mono_family()))
                .color(palette.ink_muted),
            );
        });
    });
}

fn render_ai_setup_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    secrets_ui: &mut SecretUiState,
    ai_state: &AiRuntimeUiState,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        let content_w = (ui.available_width() - 28.0).max(320.0);
        ui.vertical(|ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            ui.add_space(10.0);
            ui.label(
                RichText::new("Give AQIRO an AI assistant.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Optional: connect Groq for fast cloud responses or use a local Ollama model. Models are discovered dynamically — nothing is hardcoded.",
                    )
                    .font(FontId::new(12.0, mono_family()))
                    .color(palette.ink_muted),
                )
                .wrap(),
            );
            ui.add_space(16.0);

            ui.label(
                RichText::new("ACTIVE AI PROVIDER")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);
            let card_gap = 12.0;
            let card_w = ((content_w - card_gap) * 0.5).floor().max(220.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = card_gap;
                for (kind, subtitle) in [
                    (
                        AiProviderKind::Groq,
                        "Fast cloud inference (requires free Groq API key)",
                    ),
                    (
                        AiProviderKind::Ollama,
                        "Local models on your machine (http://localhost:11434)",
                    ),
                ] {
                    let selected = config.ai.provider == kind;
                    ui.allocate_ui_with_layout(
                        Vec2::new(card_w, 86.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            let resp = egui::Frame::new()
                                .fill(if selected {
                                    palette.parchment
                                } else {
                                    palette.capsule_alt_bg
                                })
                                .stroke(if selected {
                                    Stroke::new(1.5, palette.terracotta)
                                } else {
                                    palette.hairline_stroke()
                                })
                                .corner_radius(CornerRadius::ZERO)
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    let inner_w = (card_w - 28.0).max(160.0);
                                    ui.set_width(inner_w);
                                    ui.set_min_height(56.0);
                                    ui.label(
                                        RichText::new(kind.display_name())
                                            .font(FontId::new(14.0, mono_medium_family()))
                                            .color(palette.ink),
                                    );
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(subtitle)
                                                .font(FontId::new(11.0, mono_family()))
                                                .color(palette.ink_muted),
                                        )
                                        .wrap(),
                                    );
                                })
                                .response
                                .interact(egui::Sense::click());
                            if resp.clicked() {
                                config.ai.provider = kind;
                                cmds.push(OnboardingCommand::SwitchAiProvider(kind));
                            }
                        },
                    );
                }
            });

            ui.add_space(16.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(14.0);

            match config.ai.provider {
                AiProviderKind::Groq => {
                    ui.allocate_ui_with_layout(
                        Vec2::new(content_w, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new("GROQ API KEY (STORED IN OS CREDENTIAL MANAGER)")
                                    .font(FontId::new(10.5, broad_sans_family()))
                                    .color(palette.ink_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if render_small_capsule(ui, palette, "GET FREE API KEY").clicked() {
                                    cmds.push(OnboardingCommand::OpenUrl(
                                        "https://console.groq.com/keys".to_string(),
                                    ));
                                }
                            });
                        },
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if secrets_ui.groq_key_present {
                            format!("Stored key: {}", secrets_ui.groq_key_preview)
                        } else {
                            "No Groq API key saved yet.".to_string()
                        })
                        .font(FontId::new(11.5, mono_family()))
                        .color(if secrets_ui.groq_key_present {
                            palette.terracotta
                        } else {
                            palette.ink_muted
                        }),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut secrets_ui.groq_key_input)
                                .password(!secrets_ui.groq_key_visible)
                                .hint_text("gsk_...")
                                .desired_width((content_w - 330.0).clamp(220.0, 340.0))
                                .font(FontId::new(12.0, mono_family())),
                        );
                        if render_small_capsule(
                            ui,
                            palette,
                            if secrets_ui.groq_key_visible {
                                "HIDE"
                            } else {
                                "SHOW"
                            },
                        )
                        .clicked()
                        {
                            secrets_ui.groq_key_visible = !secrets_ui.groq_key_visible;
                        }
                        if render_small_capsule(ui, palette, "SAVE KEY").clicked() {
                            let val = secrets_ui.groq_key_input.trim().to_string();
                            if !val.is_empty() {
                                cmds.push(OnboardingCommand::SaveGroqKey(val));
                            }
                        }
                        if ui
                            .add_enabled(
                                !secrets_ui.groq_testing,
                                egui::Button::new(
                                    RichText::new(if secrets_ui.groq_testing {
                                        "TESTING..."
                                    } else {
                                        "TEST CONNECTION"
                                    })
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.capsule_alt_ink),
                                )
                                .fill(palette.capsule_alt_bg)
                                .stroke(palette.hairline_stroke())
                                .corner_radius(palette.capsule_radius),
                            )
                            .clicked()
                        {
                            cmds.push(OnboardingCommand::TestGroqConnection);
                        }
                    });
                    if let Some((ok, msg)) = &secrets_ui.groq_status {
                        ui.add_space(6.0);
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
                    if !ai_state.groq_models.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Discovered {} Groq chat model(s). First active model: {}",
                                ai_state.groq_models.len(),
                                ai_state.groq_models[0].id
                            ))
                            .font(FontId::new(11.0, mono_family()))
                            .color(palette.ink_muted),
                        );
                    }
                }
                AiProviderKind::Ollama => {
                    ui.label(
                        RichText::new("LOCAL OLLAMA ENDPOINT")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut config.ai.ollama.server_url)
                                .hint_text("http://localhost:11434")
                                .desired_width((content_w - 280.0).clamp(220.0, 320.0))
                                .font(FontId::new(12.0, mono_family())),
                        );
                        if ui
                            .add_enabled(
                                !secrets_ui.ollama_testing,
                                egui::Button::new(
                                    RichText::new(if secrets_ui.ollama_testing {
                                        "CHECKING..."
                                    } else {
                                        "TEST OLLAMA"
                                    })
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.capsule_alt_ink),
                                )
                                .fill(palette.capsule_alt_bg)
                                .stroke(palette.hairline_stroke())
                                .corner_radius(palette.capsule_radius),
                            )
                            .clicked()
                        {
                            cmds.push(OnboardingCommand::SaveProgress);
                            cmds.push(OnboardingCommand::TestOllamaConnection);
                        }
                        if render_small_capsule(ui, palette, "REFRESH MODELS").clicked() {
                            cmds.push(OnboardingCommand::RefreshAiModels(AiProviderKind::Ollama));
                        }
                    });
                    if let Some((ok, msg)) = &secrets_ui.ollama_status {
                        ui.add_space(6.0);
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
                    if !ai_state.ollama_models.is_empty() {
                        let list = ai_state
                            .ollama_models
                            .iter()
                            .take(4)
                            .map(|m| m.display_name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Available local models: {list}"))
                                .font(FontId::new(11.0, mono_family()))
                                .color(palette.ink_muted),
                        );
                    }
                }
            }
        });
    });
}

fn render_web_grounding_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    secrets_ui: &mut SecretUiState,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        let content_w = (ui.available_width() - 28.0).max(320.0);
        ui.vertical(|ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            ui.add_space(10.0);
            ui.label(
                RichText::new("Get answers backed by the web.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Optional: enable live web search for AI Mode using SerpAPI so responses include real-time web context and source links.",
                )
                .font(FontId::new(12.0, mono_family()))
                .color(palette.ink_muted),
            );
            ui.add_space(16.0);

            egui::Frame::new()
                .fill(palette.parchment)
                .stroke(palette.hairline_stroke())
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("COMPLETELY OPTIONAL — NEVER HIDES ERRORS")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.accent_ink),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Web grounding is OFF by default. If turned on later without a SerpAPI key or if a search fails, AQIRO warns you clearly instead of pretending answers are web-grounded.",
                        )
                        .font(FontId::new(11.5, mono_family()))
                        .color(palette.ink),
                    );
                });

            ui.add_space(14.0);
            ui.allocate_ui_with_layout(
                Vec2::new(content_w, 26.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(
                        RichText::new("SERPAPI KEY (STORED IN OS CREDENTIAL MANAGER)")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if render_small_capsule(ui, palette, "GET SERPAPI KEY").clicked() {
                            cmds.push(OnboardingCommand::OpenUrl(
                                "https://serpapi.com/manage-api-key".to_string(),
                            ));
                        }
                    });
                },
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(if secrets_ui.serpapi_key_present {
                    format!("Stored key: {}", secrets_ui.serpapi_key_preview)
                } else {
                    "No SerpAPI key saved yet.".to_string()
                })
                .font(FontId::new(11.5, mono_family()))
                .color(if secrets_ui.serpapi_key_present {
                    palette.terracotta
                } else {
                    palette.ink_muted
                }),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut secrets_ui.serpapi_key_input)
                        .password(!secrets_ui.serpapi_key_visible)
                        .hint_text("Enter SerpAPI key...")
                        .desired_width((content_w - 300.0).clamp(220.0, 340.0))
                        .font(FontId::new(12.0, mono_family())),
                );
                if render_small_capsule(
                    ui,
                    palette,
                    if secrets_ui.serpapi_key_visible {
                        "HIDE"
                    } else {
                        "SHOW"
                    },
                )
                .clicked()
                {
                    secrets_ui.serpapi_key_visible = !secrets_ui.serpapi_key_visible;
                }
                if render_small_capsule(ui, palette, "SAVE KEY").clicked() {
                    let val = secrets_ui.serpapi_key_input.trim().to_string();
                    if !val.is_empty() {
                        cmds.push(OnboardingCommand::SaveSerpApiKey(val));
                    }
                }
                if ui
                    .add_enabled(
                        !secrets_ui.serpapi_testing,
                        egui::Button::new(
                            RichText::new(if secrets_ui.serpapi_testing {
                                "TESTING..."
                            } else {
                                "TEST SERPAPI"
                            })
                            .font(FontId::new(10.5, mono_medium_family()))
                            .color(palette.capsule_alt_ink),
                        )
                        .fill(palette.capsule_alt_bg)
                        .stroke(palette.hairline_stroke())
                        .corner_radius(palette.capsule_radius),
                    )
                    .clicked()
                {
                    cmds.push(OnboardingCommand::TestSerpApiConnection);
                }
            });
            if let Some((ok, msg)) = &secrets_ui.serpapi_status {
                ui.add_space(6.0);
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
            if ui
                .checkbox(
                    &mut config.ai.web_grounding.enabled_by_default,
                    "Enable \"Search the web\" by default when switching to AI Mode",
                )
                .changed()
            {
                cmds.push(OnboardingCommand::SaveProgress);
            }
        });
    });
}

fn render_search_modes_screen(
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
                RichText::new("Three focused search modes.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Cycle smoothly between local files & apps, web search engines, and AI while the launcher is focused — never captured in other apps.",
                )
                .font(FontId::new(12.0, mono_family()))
                .color(palette.ink_muted),
            );
            ui.add_space(14.0);

            egui::Frame::new()
                .fill(palette.parchment)
                .stroke(palette.hairline_stroke())
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (idx, mode) in SearchMode::ALL.iter().enumerate() {
                            if idx > 0 {
                                ui.label(
                                    RichText::new("  →  ")
                                        .font(FontId::new(13.0, mono_medium_family()))
                                        .color(palette.accent_ink),
                                );
                            }
                            let is_def = config.default_search_mode == *mode;
                            ui.label(
                                RichText::new(mode.label())
                                    .font(FontId::new(13.0, mono_medium_family()))
                                    .color(if is_def {
                                        palette.terracotta
                                    } else {
                                        palette.ink
                                    }),
                            );
                        }
                    });
                });

            ui.add_space(16.0);
            ui.label(
                RichText::new(
                    "MODE & INTELLI SEARCH SHORTCUTS (ACTIVE ONLY WHEN AQIRO IS FOCUSED)",
                )
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            for (label, target, current) in [
                (
                    "Next Mode",
                    OnboardingShortcutTarget::NextMode,
                    config.hotkeys.next_mode.as_str(),
                ),
                (
                    "Previous Mode",
                    OnboardingShortcutTarget::PrevMode,
                    config.hotkeys.prev_mode.as_str(),
                ),
                (
                    "Toggle Intelli Search",
                    OnboardingShortcutTarget::Intelli,
                    config.hotkeys.toggle_intelli.as_str(),
                ),
            ] {
                let capturing = state.capturing_target == Some(target);
                ui.horizontal_wrapped(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(130.0, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(label)
                                    .font(FontId::new(12.5, mono_medium_family()))
                                    .color(palette.ink),
                            );
                        },
                    );
                    egui::Frame::new()
                        .fill(palette.parchment)
                        .stroke(if capturing {
                            Stroke::new(1.5, palette.terracotta)
                        } else {
                            palette.hairline_stroke()
                        })
                        .corner_radius(CornerRadius::ZERO)
                        .inner_margin(Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(if capturing {
                                    "Press new shortcut keys (Esc to cancel)...".to_string()
                                } else {
                                    current.to_ascii_uppercase()
                                })
                                .font(FontId::new(12.0, mono_medium_family()))
                                .color(if capturing {
                                    palette.terracotta
                                } else {
                                    palette.ink
                                }),
                            );
                        });
                    ui.add_space(8.0);
                    if render_small_capsule(
                        ui,
                        palette,
                        if capturing { "CANCEL" } else { "SET SHORTCUT" },
                    )
                    .clicked()
                    {
                        state.capturing_target = if capturing { None } else { Some(target) };
                    }
                });
                ui.add_space(8.0);
            }

            if render_small_capsule(ui, palette, "RESTORE MODE & INTELLI DEFAULTS").clicked() {
                state.capturing_target = None;
                cmds.push(OnboardingCommand::RestoreDefaultModeShortcuts);
            }

            if let Some((ok, msg)) = &state.mode_shortcut_feedback {
                ui.add_space(6.0);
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
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_personalize_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    state: &mut OnboardingState,
    hotkey_status_detail: &str,
    theme_registry: &ThemeRegistry,
    system_is_dark: bool,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.vertical(|ui| {
            let max_w = (ui.available_width() - 36.0).max(320.0);
            ui.set_max_width(max_w);
            ui.add_space(10.0);
            ui.label(
                RichText::new("Make AQIRO feel like yours.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Choose from five Japanese-inspired themes and customize your brightness mode. You can change this anytime in Settings.",
                )
                .font(FontId::new(12.0, mono_family()))
                .color(palette.ink_muted),
            );
            ui.add_space(12.0);

            // Brightness mode pills
            let follow_label = if cfg!(windows) {
                "Follow Windows"
            } else {
                "Follow System"
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("BRIGHTNESS")
                        .font(FontId::new(10.5, broad_sans_family()))
                        .color(palette.ink_muted),
                );
                ui.add_space(10.0);
                for (mode, label) in [
                    (ThemeMode::System, follow_label),
                    (ThemeMode::Light, "Light"),
                    (ThemeMode::Dark, "Dark"),
                ] {
                    let selected = config.appearance.theme == mode;
                    let (fill, fg, stroke) = if selected {
                        (palette.capsule_bg, palette.capsule_ink, Stroke::NONE)
                    } else {
                        (
                            palette.capsule_alt_bg,
                            palette.capsule_alt_ink,
                            palette.hairline_stroke(),
                        )
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(label)
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(fg),
                            )
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(palette.capsule_radius)
                            .min_size(Vec2::new(72.0, 26.0)),
                        )
                        .clicked()
                    {
                        config.appearance.theme = mode;
                        cmds.push(OnboardingCommand::ThemeChanged);
                    }
                    ui.add_space(4.0);
                }
            });

            ui.add_space(12.0);
            ui.label(
                RichText::new("JAPANESE THEME COLLECTION")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            let effective_is_dark =
                ThemeManager::resolve_is_dark(&config.appearance, system_is_dark);
            let jp_themes = theme_registry.japanese_themes();
            let grid_w = (max_w - 16.0).max(260.0);
            let cols = if grid_w >= 580.0 { 2 } else { 1 };
            let gap = 12.0;
            let card_w = ((grid_w - gap * (cols as f32 - 1.0)) / cols as f32)
                .floor()
                .max(240.0);
            for row in jp_themes.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for def in row {
                        let is_active = config.appearance.active_theme_id == def.id;
                        let is_preview = state.preview_theme_id.as_deref() == Some(def.id.as_str());
                        match render_theme_card_preview(
                            ui,
                            palette,
                            def,
                            effective_is_dark,
                            card_w,
                            is_active,
                            is_preview,
                        ) {
                            ThemeCardAction::Apply => {
                                state.preview_theme_id = None;
                                cmds.push(OnboardingCommand::SelectTheme(def.id.clone()));
                            }
                            ThemeCardAction::Preview => {
                                state.preview_theme_id = Some(def.id.clone());
                                cmds.push(OnboardingCommand::PreviewTheme(Some(def.id.clone())));
                            }
                            ThemeCardAction::None => {}
                        }
                    }
                });
                ui.add_space(8.0);
            }

            // Optional Adaptive Theme opt-in (off by default; requires explicit user consent)
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(palette.parchment)
                .stroke(palette.hairline_stroke())
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    let mut adaptive_on = config.appearance.adaptive.enabled;
                    if ui
                        .checkbox(&mut adaptive_on, "Enable Adaptive Theme (optional)")
                        .changed()
                    {
                        config.appearance.adaptive.enabled = adaptive_on;
                        cmds.push(OnboardingCommand::ToggleAdaptive(adaptive_on));
                    }
                    ui.label(
                        RichText::new(
                            "AQIRO can adapt its colours to your desktop wallpaper while keeping your chosen visual style.",
                        )
                        .font(FontId::new(11.0, mono_family()))
                        .color(palette.ink_muted),
                    );
                });

            ui.add_space(16.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(14.0);

            ui.label(
                RichText::new("GLOBAL KEYBOARD SHORTCUT")
                    .font(FontId::new(10.5, broad_sans_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                let capturing_launcher =
                    state.capturing_target == Some(OnboardingShortcutTarget::Launcher);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(if capturing_launcher {
                        Stroke::new(1.5, palette.terracotta)
                    } else {
                        palette.hairline_stroke()
                    })
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        let txt = if capturing_launcher {
                            "Press new shortcut keys (Esc to cancel)...".to_string()
                        } else {
                            config.hotkeys.toggle_launcher.to_ascii_uppercase()
                        };
                        ui.label(
                            RichText::new(txt)
                                .font(FontId::new(13.0, mono_medium_family()))
                                .color(if capturing_launcher {
                                    palette.terracotta
                                } else {
                                    palette.ink
                                }),
                        );
                    });

                ui.add_space(10.0);
                if render_small_capsule(
                    ui,
                    palette,
                    if capturing_launcher {
                        "CANCEL"
                    } else {
                        "SET SHORTCUT"
                    },
                )
                .clicked()
                {
                    state.capturing_target = if capturing_launcher {
                        None
                    } else {
                        Some(OnboardingShortcutTarget::Launcher)
                    };
                }
                ui.add_space(6.0);
                if render_small_capsule(ui, palette, "RESTORE DEFAULT").clicked() {
                    state.capturing_target = None;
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
    secrets_ui: &SecretUiState,
    theme_registry: &ThemeRegistry,
    logo_tex: Option<&TextureHandle>,
) {
    ui.horizontal_top(|ui| {
        ui.add_space(28.0);
        let total_w = (ui.available_width() - 28.0).max(400.0);
        let gap = 24.0;
        let left_w = (total_w * 0.57).floor().max(280.0);
        let right_w = (total_w - left_w - gap).floor().max(220.0);

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(left_w);
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Everything is within reach.")
                        .font(FontId::new(34.0, serif_family()))
                        .color(palette.ink),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Your desktop is ready for a simpler way to find things.")
                        .font(FontId::new(12.0, mono_family()))
                        .color(palette.ink_muted),
                );

                ui.add_space(10.0);
                draw_hairline(ui, palette.rule);
                ui.add_space(10.0);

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
                let ai_summary = match config.ai.provider {
                    AiProviderKind::Groq => {
                        if secrets_ui.groq_key_present {
                            "Groq (API key saved)"
                        } else {
                            "Groq (configure key in Settings)"
                        }
                    }
                    AiProviderKind::Ollama => "Ollama (local)",
                };
                let grounding_summary = if config.ai.web_grounding.enabled_by_default {
                    if secrets_ui.serpapi_key_present {
                        "Enabled (SerpAPI key saved)"
                    } else {
                        "Enabled (add SerpAPI key later)"
                    }
                } else {
                    "Off by default"
                };
                let mode_keys = format!(
                    "{} / {}",
                    config.hotkeys.prev_mode, config.hotkeys.next_mode
                );
                let theme_name = theme_registry
                    .get(&config.appearance.active_theme_id)
                    .name
                    .as_str();
                let adaptive_str = if config.appearance.adaptive.enabled {
                    "Enabled (wallpaper synced)"
                } else {
                    "Off (manual theme palette)"
                };
                let updates_str = if !config.updates.automatic_update_checks {
                    "Manual checks only"
                } else if config.updates.effective_automatic_downloads() {
                    "Daily checks + Windows auto-download"
                } else {
                    "Daily notifications"
                };

                for (k, v) in [
                    ("THEME", theme_name),
                    ("ADAPTIVE", adaptive_str),
                    ("SHORTCUT", config.hotkeys.toggle_launcher.as_str()),
                    ("MODE SWITCH", mode_keys.as_str()),
                    (
                        "WEB ENGINE",
                        config.web_search.default_engine.display_name(),
                    ),
                    ("AI ASSISTANT", ai_summary),
                    ("WEB GROUNDING", grounding_summary),
                    ("STARTUP", startup_val),
                    ("UPDATES", updates_str),
                    ("PROVIDERS", prov_summary.as_str()),
                    (
                        "INDEXED FOLDERS",
                        &format!(
                            "{} search / {} intelli",
                            config.search.indexed_directories.len(),
                            config.intelli.indexed_directories.len()
                        ),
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
                    ui.add_space(4.5);
                }

                ui.add_space(10.0);
                // Compact visual preview of the AQIRO launcher bar
                egui::Frame::new()
                    .fill(palette.capsule_alt_bg)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width((left_w - 28.0).max(220.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("AQIRO")
                                    .font(FontId::new(15.0, serif_family()))
                                    .color(palette.ink),
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Everything, one search away...")
                                    .font(FontId::new(11.5, mono_family()))
                                    .color(palette.ink_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(
                                        config.hotkeys.toggle_launcher.to_ascii_uppercase(),
                                    )
                                    .font(FontId::new(10.5, mono_medium_family()))
                                    .color(palette.accent_ink),
                                );
                            });
                        });
                    });
            },
        );

        ui.add_space(gap);

        // Windows Application Identity Preview Tile (uses actual .ico artwork)
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(right_w);
                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(palette.parchment)
                    .stroke(palette.hairline_stroke())
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_width((right_w - 44.0).max(180.0));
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
                                    RichText::new(if cfg!(windows) {
                                        "AQIRO.exe"
                                    } else {
                                        "aqiro"
                                    })
                                    .font(FontId::new(18.0, mono_medium_family()))
                                    .color(palette.ink),
                                );
                                ui.label(
                                    RichText::new(if cfg!(windows) {
                                        "Windows application"
                                    } else {
                                        "Linux desktop launcher"
                                    })
                                    .font(FontId::new(12.0, mono_family()))
                                    .color(palette.ink_muted),
                                );
                                ui.label(
                                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                        .font(FontId::new(11.0, mono_family()))
                                        .color(palette.accent_ink),
                                );
                            });
                        });
                    });
            },
        );
    });
}

fn render_updates_screen(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    config: &mut AppConfig,
    cmds: &mut Vec<OnboardingCommand>,
) {
    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.vertical(|ui| {
            let content_w = (ui.available_width() - 28.0).clamp(320.0, 760.0);
            ui.set_max_width(content_w);
            ui.add_space(10.0);
            ui.label(
                RichText::new("Stay up to date.")
                    .font(FontId::new(34.0, serif_family()))
                    .color(palette.ink),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Get the latest AQIRO features, improvements and fixes.")
                    .font(FontId::new(12.5, mono_family()))
                    .color(palette.ink_muted),
            );
            ui.add_space(14.0);
            draw_hairline(ui, palette.rule);
            ui.add_space(14.0);

            egui::Frame::new()
                .fill(palette.parchment)
                .stroke(palette.hairline_stroke())
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width((content_w - 32.0).max(260.0));
                    ui.label(
                        RichText::new("AUTOMATICALLY CHECK FOR UPDATES")
                            .font(FontId::new(10.5, broad_sans_family()))
                            .color(palette.ink_muted),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "AQIRO will periodically check whether a newer version is available.",
                            )
                            .font(FontId::new(12.0, mono_family()))
                            .color(palette.ink_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    if ui
                        .checkbox(
                            &mut config.updates.automatic_update_checks,
                            "Enabled (recommended — checks once per day in the background)",
                        )
                        .changed()
                    {
                        cmds.push(OnboardingCommand::SaveProgress);
                    }
                });

            ui.add_space(12.0);

            egui::Frame::new()
                .fill(palette.parchment)
                .stroke(palette.hairline_stroke())
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width((content_w - 32.0).max(260.0));
                    if cfg!(windows) {
                        ui.label(
                            RichText::new("AUTOMATICALLY DOWNLOAD WINDOWS UPDATES")
                                .font(FontId::new(10.5, broad_sans_family()))
                                .color(palette.ink_muted),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Download new AQIRO installers in the background when updates are available.",
                                )
                                .font(FontId::new(12.0, mono_family()))
                                .color(palette.ink_muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                        if ui
                            .checkbox(
                                &mut config.updates.automatic_downloads,
                                "Enabled (downloads and verifies checksum before prompting to install)",
                            )
                            .changed()
                        {
                            cmds.push(OnboardingCommand::SaveProgress);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Optional — AQIRO never silently closes or installs without asking first.",
                            )
                            .font(FontId::new(11.0, mono_family()))
                            .color(palette.ink_muted),
                        );
                    } else {
                        ui.label(
                            RichText::new("LINUX UPDATE NOTIFICATIONS")
                                .font(FontId::new(10.5, broad_sans_family()))
                                .color(palette.ink_muted),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "On Linux, AQIRO notifies you when a newer version is published and directs you to the official GitHub Releases page so you can download and install the matching .rpm, .deb, or AppImage package manually.",
                                )
                                .font(FontId::new(12.0, mono_family()))
                                .color(palette.ink_muted),
                            )
                            .wrap(),
                        );
                    }
                });
        });
    });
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
