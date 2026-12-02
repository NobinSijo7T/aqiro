// Hallmark · shape: app screen · genre: editorial · theme: Wallpaper Projects (DESIGN.md locked) · v2.0.0
// Critique: Warm ivory #fbf9f3, charcoal #1e1e1e, white #ffffff, and terracotta/caramel/espresso accents drawn from the AQIRO icon and onboarding artwork.

use aqiro_core::{AppConfig, ThemeMode};
use egui::{Color32, CornerRadius, Stroke};

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    // Locked DESIGN.md surface & ink tokens
    pub canvas: Color32,          // #fbf9f3 (light) / #1e1e1e (dark)
    pub canvas_hover: Color32,    // subtle warm tint on hover
    pub parchment: Color32,       // subtle warm editorial band (#f2ece1 / #262320)
    pub ink: Color32,             // #1e1e1e (light) / #fbf9f3 (dark)
    pub ink_muted: Color32,       // subdued ink for paths & hints
    pub reverse: Color32,         // #ffffff (reversed text & light capsules)
    pub closing_bg: Color32,      // #1e1e1e charcoal closing band
    pub closing_ink: Color32,     // #ffffff text on closing band
    pub closing_muted: Color32,   // muted text on closing band
    pub rule: Color32,            // 1px hairline structural rules
    pub capsule_bg: Color32,      // dark capsule fill (#1e1e1e)
    pub capsule_ink: Color32,     // capsule text (#ffffff)
    pub capsule_alt_bg: Color32,  // light capsule fill (#ffffff)
    pub capsule_alt_ink: Color32, // light capsule ink (#1e1e1e)
    pub accent: Color32,          // configurable highlight / match accent
    // AQIRO artwork-derived warm editorial accents
    pub terracotta: Color32, // #b8472a sun accent
    pub caramel: Color32,    // #b98a5c warm ribbon accent
    pub espresso: Color32,   // #3b241a deep brown
    pub danger: Color32,     // restrained terracotta-red for destructive confirmations
    pub panel_radius: CornerRadius,
    pub capsule_radius: CornerRadius,
    pub font_size: f32,
}

impl ThemePalette {
    pub fn from_config(config: &AppConfig, ctx: &egui::Context) -> Self {
        let is_dark = match config.appearance.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => ctx.system_theme() == Some(egui::Theme::Dark),
        };

        let [ar, ag, ab] = config.parse_accent_rgb();
        let alpha = (config.appearance.opacity.clamp(0.60, 1.0) * 255.0) as u8;
        let panel_radius =
            CornerRadius::same(config.appearance.border_radius.clamp(0.0, 24.0) as u8);
        let capsule_radius = CornerRadius::same(20);
        let font_size = config.appearance.font_size.clamp(12.0, 18.0);

        let terracotta = Color32::from_rgb(184, 71, 42);
        let caramel = Color32::from_rgb(185, 138, 92);
        let espresso = Color32::from_rgb(59, 36, 26);

        if is_dark {
            let charcoal = Color32::from_rgba_unmultiplied(30, 30, 30, alpha);
            let ivory = Color32::from_rgb(251, 249, 243);
            let white = Color32::from_rgb(255, 255, 255);
            let accent = if [ar, ag, ab] == [30, 30, 30] {
                ivory
            } else {
                Color32::from_rgb(ar, ag, ab)
            };
            Self {
                is_dark: true,
                canvas: charcoal,
                canvas_hover: Color32::from_rgba_unmultiplied(44, 43, 41, alpha),
                parchment: Color32::from_rgb(38, 35, 32),
                ink: ivory,
                ink_muted: Color32::from_rgb(176, 170, 160),
                reverse: Color32::from_rgb(30, 30, 30),
                closing_bg: Color32::from_rgb(18, 18, 18),
                closing_ink: white,
                closing_muted: Color32::from_rgb(176, 173, 166),
                rule: Color32::from_rgba_unmultiplied(251, 249, 243, 60),
                capsule_bg: white,
                capsule_ink: Color32::from_rgb(30, 30, 30),
                capsule_alt_bg: charcoal,
                capsule_alt_ink: white,
                accent,
                terracotta: Color32::from_rgb(206, 94, 62),
                caramel,
                espresso,
                danger: Color32::from_rgb(214, 92, 74),
                panel_radius,
                capsule_radius,
                font_size,
            }
        } else {
            let ivory = Color32::from_rgba_unmultiplied(251, 249, 243, alpha);
            let charcoal = Color32::from_rgb(30, 30, 30);
            let white = Color32::from_rgb(255, 255, 255);
            Self {
                is_dark: false,
                canvas: ivory,
                canvas_hover: Color32::from_rgba_unmultiplied(240, 236, 226, alpha),
                parchment: Color32::from_rgb(242, 236, 225),
                ink: charcoal,
                ink_muted: Color32::from_rgb(96, 89, 80),
                reverse: white,
                closing_bg: charcoal,
                closing_ink: white,
                closing_muted: Color32::from_rgb(189, 185, 178),
                rule: charcoal,
                capsule_bg: charcoal,
                capsule_ink: white,
                capsule_alt_bg: white,
                capsule_alt_ink: charcoal,
                accent: Color32::from_rgb(ar, ag, ab),
                terracotta,
                caramel,
                espresso,
                danger: Color32::from_rgb(176, 48, 36),
                panel_radius,
                capsule_radius,
                font_size,
            }
        }
    }

    pub fn hairline_stroke(&self) -> Stroke {
        Stroke::new(1.0, self.rule)
    }

    pub fn apply_to_ctx(&self, ctx: &egui::Context) {
        let mut visuals = if self.is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = self.canvas;
        visuals.window_stroke = self.hairline_stroke();
        visuals.window_corner_radius = self.panel_radius;
        visuals.selection.bg_fill = self.capsule_bg;
        visuals.selection.stroke = Stroke::new(1.0, self.capsule_ink);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.noninteractive.bg_stroke = self.hairline_stroke();
        visuals.widgets.inactive.bg_fill = self.capsule_alt_bg;
        visuals.widgets.inactive.bg_stroke = self.hairline_stroke();
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.inactive.corner_radius = self.capsule_radius;
        visuals.widgets.hovered.bg_fill = self.canvas_hover;
        visuals.widgets.hovered.bg_stroke = self.hairline_stroke();
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.hovered.corner_radius = self.capsule_radius;
        visuals.widgets.active.bg_fill = self.capsule_bg;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.capsule_ink);
        visuals.widgets.active.corner_radius = self.capsule_radius;
        ctx.set_visuals(visuals);
    }
}
