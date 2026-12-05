use aqiro_core::AppConfig;
use aqiro_theme::{RgbaColor, ThemeManager, ThemeRegistry, ThemeTokens};
use egui::{Color32, CornerRadius, Stroke};

pub fn to_color32(c: RgbaColor) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub fn to_color32_opaque(c: RgbaColor) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub tokens: ThemeTokens,

    // Semantic surface & ink shortcuts consumed uniformly across AQIRO views
    pub canvas: Color32,
    pub canvas_hover: Color32,
    pub parchment: Color32,
    pub ink: Color32,
    pub ink_muted: Color32,
    pub reverse: Color32,
    pub closing_bg: Color32,
    pub closing_ink: Color32,
    pub closing_muted: Color32,
    pub rule: Color32,
    pub capsule_bg: Color32,
    pub capsule_ink: Color32,
    pub capsule_alt_bg: Color32,
    pub capsule_alt_ink: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub terracotta: Color32,
    pub caramel: Color32,
    pub espresso: Color32,
    pub danger: Color32,
    pub panel_radius: CornerRadius,
    pub capsule_radius: CornerRadius,
    pub font_size: f32,
}

impl ThemePalette {
    pub fn from_config(config: &AppConfig, ctx: &egui::Context) -> Self {
        let system_is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let mgr = ThemeManager::new(ThemeRegistry::default());
        let tokens = mgr.resolve_base_tokens(&config.appearance, system_is_dark);
        Self::from_tokens(tokens, config.appearance.font_size)
    }

    pub fn from_tokens(tokens: ThemeTokens, font_size: f32) -> Self {
        let font_size = font_size.clamp(14.0, 18.0);
        let panel_radius = CornerRadius::same(tokens.effect.corner_radius.clamp(0.0, 24.0) as u8);
        let capsule_radius =
            CornerRadius::same(tokens.effect.capsule_radius.clamp(4.0, 24.0) as u8);

        let bg_primary = to_color32(tokens.background.primary);
        let bg_secondary = to_color32_opaque(tokens.background.secondary);
        let surf_elevated = to_color32_opaque(tokens.surface.elevated);
        let surf_hover = to_color32(tokens.surface.hover);
        let text_primary = to_color32_opaque(tokens.text.primary);
        let text_muted = to_color32_opaque(tokens.text.secondary);
        let text_accent = to_color32_opaque(tokens.text.accent);
        let accent_primary = to_color32_opaque(tokens.accent.primary);
        let accent_secondary = to_color32_opaque(tokens.accent.secondary);
        let accent_tertiary = to_color32_opaque(tokens.accent.tertiary);

        let (closing_bg, closing_ink, closing_muted) = if tokens.is_dark {
            (
                to_color32_opaque(tokens.background.secondary),
                text_primary,
                to_color32_opaque(tokens.text.muted),
            )
        } else {
            // Preserve DESIGN.md editorial dark closing band when light paper background is used,
            // anchored harmoniously to the theme's deepest neutral or ink color.
            (
                text_primary,
                surf_elevated,
                to_color32_opaque(tokens.text.secondary.mix_rgb(tokens.surface.elevated, 0.45)),
            )
        };

        let capsule_bg = to_color32_opaque(tokens.accent.primary);
        let capsule_ink = Self::best_contrast_ink(&tokens, tokens.accent.primary);
        let capsule_alt_bg = to_color32_opaque(tokens.control.background);
        let capsule_alt_ink = to_color32_opaque(tokens.text.primary);

        Self {
            is_dark: tokens.is_dark,
            canvas: bg_primary,
            canvas_hover: surf_hover,
            parchment: bg_secondary,
            ink: text_primary,
            ink_muted: text_muted,
            reverse: to_color32_opaque(tokens.text.inverse),
            closing_bg,
            closing_ink,
            closing_muted,
            rule: to_color32(tokens.border.default),
            capsule_bg,
            capsule_ink,
            capsule_alt_bg,
            capsule_alt_ink,
            accent: accent_primary,
            accent_ink: text_accent,
            terracotta: accent_primary,
            caramel: accent_secondary,
            espresso: accent_tertiary,
            danger: to_color32_opaque(tokens.status.error),
            panel_radius,
            capsule_radius,
            font_size,
            tokens,
        }
    }

    pub fn hairline_stroke(&self) -> Stroke {
        Stroke::new(1.0, self.rule)
    }

    pub fn best_contrast_ink(tokens: &ThemeTokens, background: RgbaColor) -> Color32 {
        [
            tokens.text.inverse,
            tokens.text.primary,
            RgbaColor::rgb(16, 16, 16),
        ]
        .into_iter()
        .max_by(|a, b| {
            a.contrast_ratio(background)
                .total_cmp(&b.contrast_ratio(background))
        })
        .map(to_color32_opaque)
        .unwrap_or(Color32::BLACK)
    }

    pub fn focus_stroke(&self) -> Stroke {
        Stroke::new(1.5, to_color32_opaque(self.tokens.border.focus))
    }

    pub fn apply_to_ctx(&self, ctx: &egui::Context) {
        // Apply the user's base text-size setting to every egui view, including labels
        // that use explicit FontIds instead of the named text styles.
        ctx.set_zoom_factor(self.font_size / 14.0);
        let mut visuals = if self.is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = to_color32_opaque(self.tokens.surface.elevated);
        visuals.window_stroke = self.hairline_stroke();
        visuals.window_corner_radius = self.panel_radius;
        visuals.extreme_bg_color = to_color32_opaque(self.tokens.search.background);
        visuals.faint_bg_color = to_color32_opaque(self.tokens.surface.default);
        visuals.slider_trailing_fill = true;
        visuals.selection.bg_fill = self.capsule_bg;
        visuals.selection.stroke = Stroke::new(1.0, self.capsule_ink);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.noninteractive.bg_stroke = self.hairline_stroke();
        visuals.widgets.inactive.bg_fill = to_color32_opaque(self.tokens.control.background);
        visuals.widgets.inactive.bg_stroke = self.hairline_stroke();
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.inactive.corner_radius = self.capsule_radius;
        visuals.widgets.hovered.bg_fill = to_color32_opaque(self.tokens.control.hover);
        visuals.widgets.hovered.bg_stroke =
            Stroke::new(1.0, to_color32_opaque(self.tokens.border.focus));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.ink);
        visuals.widgets.hovered.corner_radius = self.capsule_radius;
        visuals.widgets.active.bg_fill = to_color32_opaque(self.tokens.control.active);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.capsule_ink);
        visuals.widgets.active.corner_radius = self.capsule_radius;
        ctx.set_visuals(visuals);
    }
}
