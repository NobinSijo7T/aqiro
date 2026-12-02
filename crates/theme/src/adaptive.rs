use crate::contrast::{ContrastAudit, ContrastValidator};
use crate::palette_extractor::ExtractedWallpaperPalette;
use crate::tokens::{RgbaColor, ThemeTokens};
use aqiro_core::{AdaptiveIntensity, AdaptiveScope, CachedAdaptiveSnapshot};

#[derive(Debug, Clone)]
pub struct AdaptiveResult {
    pub tokens: ThemeTokens,
    pub contrast_audit: ContrastAudit,
    pub snapshot: CachedAdaptiveSnapshot,
}

pub struct AdaptivePaletteGenerator;

impl AdaptivePaletteGenerator {
    /// Harmonizes `base` theme tokens with a locally extracted wallpaper palette while
    /// preserving the base theme's identity, light/dark polarity, status semantics,
    /// and strict WCAG contrast ratios.
    pub fn generate(
        base: &ThemeTokens,
        extracted: &ExtractedWallpaperPalette,
        source_key: &str,
        source_label: &str,
        intensity: AdaptiveIntensity,
        scope: AdaptiveScope,
    ) -> AdaptiveResult {
        let mut out = base.clone();
        let k = intensity.blend_factor(); // Subtle=0.24, Balanced=0.48, Expressive=0.74

        // Clamp incoming wallpaper saturation so overly neon wallpapers remain refined
        let dom_surface = moderate_for_surface(extracted.dominant, base.is_dark);
        let sec_surface = moderate_for_surface(extracted.secondary, base.is_dark);
        let wp_accent = moderate_for_accent(extracted.accent, base.is_dark);
        let wp_secondary = moderate_for_accent(extracted.secondary, base.is_dark);

        // Preserve base theme personality by capping how strongly background/accent shift:
        // Subtle: only surface undertones & secondary accent
        // Balanced: secondary/tertiary accents + surface harmony + subtle primary shift
        // Expressive: richer undertone & accent infusion while preserving theme polarity & ink
        let surface_shift = match intensity {
            AdaptiveIntensity::Subtle => 0.12,
            AdaptiveIntensity::Balanced => 0.24,
            AdaptiveIntensity::Expressive => 0.38,
        };
        let accent_primary_shift = match intensity {
            AdaptiveIntensity::Subtle => 0.10,
            AdaptiveIntensity::Balanced => 0.30,
            AdaptiveIntensity::Expressive => 0.52,
        };
        let accent_secondary_shift = k.clamp(0.22, 0.72);

        // 1. Background & Surface undertones
        out.background.primary = base
            .background
            .primary
            .mix_rgb(dom_surface, surface_shift * 0.55);
        out.background.secondary = base
            .background
            .secondary
            .mix_rgb(dom_surface, surface_shift * 0.72);
        out.background.tertiary = base
            .background
            .tertiary
            .mix_rgb(sec_surface, surface_shift * 0.75);
        out.background.overlay = base
            .background
            .overlay
            .mix_rgb(dom_surface, surface_shift * 0.65);

        out.surface.default = base
            .surface
            .default
            .mix_rgb(dom_surface, surface_shift * 0.68);
        out.surface.elevated = base
            .surface
            .elevated
            .mix_rgb(sec_surface, surface_shift * 0.55);
        out.surface.hover = base
            .surface
            .hover
            .mix_rgb(dom_surface, surface_shift * 0.72);
        out.surface.active = base
            .surface
            .active
            .mix_rgb(wp_accent, accent_secondary_shift * 0.45);
        out.surface.selected = base
            .surface
            .selected
            .mix_rgb(wp_accent, accent_secondary_shift * 0.42);
        out.surface.disabled = base
            .surface
            .disabled
            .mix_rgb(dom_surface, surface_shift * 0.40);

        // 2. Wallpaper tint overlay based on AdaptiveScope
        out.background.wallpaper_tint = match scope {
            AdaptiveScope::UiColorsOnly => RgbaColor::rgba(0, 0, 0, 0),
            AdaptiveScope::UiAndWallpaperTint | AdaptiveScope::UiTintAndAccents => {
                let tint_alpha = match intensity {
                    AdaptiveIntensity::Subtle => 16,
                    AdaptiveIntensity::Balanced => 28,
                    AdaptiveIntensity::Expressive => 42,
                };
                wp_accent.with_alpha(tint_alpha)
            }
        };

        // 3. Accents & Borders
        out.accent.primary = base.accent.primary.mix_rgb(wp_accent, accent_primary_shift);
        out.accent.secondary = base
            .accent
            .secondary
            .mix_rgb(wp_secondary, accent_secondary_shift);
        out.accent.tertiary = base
            .accent
            .tertiary
            .mix_rgb(wp_accent, accent_secondary_shift * 0.65);
        out.accent.subtle = out.accent.primary.with_alpha(base.accent.subtle.a);

        if scope == AdaptiveScope::UiTintAndAccents {
            out.effect.glow = wp_accent.with_alpha(base.effect.glow.a);
        }

        out.border.default = base
            .border
            .default
            .mix_rgb(sec_surface, surface_shift * 0.70);
        out.border.subtle = base
            .border
            .subtle
            .mix_rgb(dom_surface, surface_shift * 0.55);
        out.border.focus = out.accent.primary;
        out.border.active = out.accent.primary;

        // 4. Controls, Search bar, and Result tokens harmonized to derived theme
        out.control.background = base
            .control
            .background
            .mix_rgb(dom_surface, surface_shift * 0.55);
        out.control.hover = out.surface.hover;
        out.control.active = out.accent.primary;
        out.control.focus = out.border.focus;

        out.search.background = base
            .search
            .background
            .mix_rgb(dom_surface, surface_shift * 0.52);
        out.search.border = out.border.default;
        out.search.icon = out.accent.primary;
        out.search.focus = out.border.focus;
        out.search.selection = out.accent.subtle;

        out.result.background = out.surface.default;
        out.result.hover = out.surface.hover;
        out.result.selected = out.surface.selected;
        out.result.icon_background = out.surface.elevated;
        out.text.accent = out.accent.primary;

        // 5. Status semantics NEVER modified by wallpaper extraction (`out.status` == `base.status`).

        // 6. Strict WCAG Contrast Validation across all pairs
        let contrast_audit = ContrastValidator::validate_and_fix(&mut out, base);

        let derived_preview_hexes = out
            .preview_swatches()
            .into_iter()
            .map(|c| c.to_hex())
            .collect();

        let snapshot = CachedAdaptiveSnapshot {
            source_key: source_key.to_string(),
            source_label: source_label.to_string(),
            extracted_swatches: extracted.to_swatches(),
            dominant_hex: extracted.dominant.to_hex(),
            secondary_hex: extracted.secondary.to_hex(),
            accent_hex: extracted.accent.to_hex(),
            mean_brightness: extracted.mean_brightness,
            mean_saturation: extracted.mean_saturation,
            contrast_adjusted: contrast_audit.adjusted_tokens > 0,
            derived_preview_hexes,
        };

        AdaptiveResult {
            tokens: out,
            contrast_audit,
            snapshot,
        }
    }
}

fn moderate_for_surface(c: RgbaColor, is_dark: bool) -> RgbaColor {
    let (h, s, l) = c.to_hsl();
    let clamped_s = s.min(0.42);
    let target_l = if is_dark {
        l.clamp(0.08, 0.24)
    } else {
        l.clamp(0.84, 0.96)
    };
    RgbaColor::from_hsl(h, clamped_s, target_l, 255)
}

fn moderate_for_accent(c: RgbaColor, is_dark: bool) -> RgbaColor {
    let (h, s, l) = c.to_hsl();
    let min_s = if s > 0.05 { s.max(0.28) } else { s };
    let clamped_s = min_s.min(0.74);
    let target_l = if is_dark {
        l.clamp(0.48, 0.68)
    } else {
        l.clamp(0.32, 0.50)
    };
    RgbaColor::from_hsl(h, clamped_s, target_l, 255)
}
