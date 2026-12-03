use crate::tokens::{RgbaColor, ThemeTokens};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContrastAudit {
    pub adjusted_tokens: usize,
    pub min_primary_ratio: f64,
    pub notes: Vec<String>,
}

pub struct ContrastValidator;

impl ContrastValidator {
    /// Validates and repairs WCAG contrast across text, buttons, results, search input,
    /// and focus borders. Never modifies `tokens.status`.
    pub fn validate_and_fix(tokens: &mut ThemeTokens, fallback: &ThemeTokens) -> ContrastAudit {
        let mut audit = ContrastAudit {
            min_primary_ratio: f64::INFINITY,
            ..Default::default()
        };

        // 1. Primary text vs primary bg, surface default, surface elevated
        Self::ensure_fg(
            &mut tokens.text.primary,
            &[
                tokens.background.primary,
                tokens.surface.default,
                tokens.surface.elevated,
            ],
            4.5,
            fallback.text.primary,
            "text.primary",
            &mut audit,
        );

        // 2. Secondary text vs primary bg & surface
        Self::ensure_fg(
            &mut tokens.text.secondary,
            &[tokens.background.primary, tokens.surface.default],
            4.5,
            fallback.text.secondary,
            "text.secondary",
            &mut audit,
        );

        // 3. Muted text is still readable content, so keep WCAG AA contrast.
        Self::ensure_fg(
            &mut tokens.text.muted,
            &[tokens.background.primary, tokens.surface.default],
            4.5,
            fallback.text.muted,
            "text.muted",
            &mut audit,
        );

        // 4. Inverse text on primary accent & active controls
        Self::ensure_fg(
            &mut tokens.text.inverse,
            &[tokens.accent.primary, tokens.control.active],
            4.5,
            fallback.text.inverse,
            "text.inverse",
            &mut audit,
        );

        // 5. Accent text on canvas & elevated surface
        Self::ensure_fg(
            &mut tokens.text.accent,
            &[
                tokens.background.primary,
                tokens.surface.elevated,
                tokens.result.background,
                tokens.result.hover,
                tokens.result.selected,
            ],
            4.5,
            fallback.text.accent,
            "text.accent",
            &mut audit,
        );

        // 6. Search bar text, placeholder, icon, focus
        Self::ensure_fg(
            &mut tokens.search.text,
            &[tokens.search.background],
            4.5,
            fallback.search.text,
            "search.text",
            &mut audit,
        );
        Self::ensure_fg(
            &mut tokens.search.placeholder,
            &[tokens.search.background],
            4.5,
            fallback.search.placeholder,
            "search.placeholder",
            &mut audit,
        );
        Self::ensure_fg(
            &mut tokens.search.icon,
            &[tokens.search.background],
            3.0,
            fallback.search.icon,
            "search.icon",
            &mut audit,
        );

        // 7. Result title & description against base, hover, selected states
        Self::ensure_fg(
            &mut tokens.result.title,
            &[
                tokens.result.background,
                tokens.result.hover,
                tokens.result.selected,
            ],
            4.5,
            fallback.result.title,
            "result.title",
            &mut audit,
        );
        Self::ensure_fg(
            &mut tokens.result.description,
            &[
                tokens.result.background,
                tokens.result.hover,
                tokens.result.selected,
            ],
            4.5,
            fallback.result.description,
            "result.description",
            &mut audit,
        );

        // Ensure selected result still contrasts strongly with either inverse or title
        let selected_bg = tokens.result.selected;
        if tokens.text.inverse.contrast_ratio(selected_bg) < 4.5
            && tokens.result.title.contrast_ratio(selected_bg) < 4.5
        {
            Self::ensure_fg(
                &mut tokens.text.inverse,
                &[selected_bg, tokens.accent.primary],
                4.5,
                fallback.text.inverse,
                "result.selected_text",
                &mut audit,
            );
        }

        // 8. Focus indicator border contrast
        Self::ensure_fg(
            &mut tokens.border.focus,
            &[tokens.background.primary, tokens.surface.default],
            3.0,
            fallback.border.focus,
            "border.focus",
            &mut audit,
        );
        tokens.control.focus = tokens.border.focus;
        tokens.search.focus = tokens.border.focus;

        // Measure worst primary ratio
        for bg in [
            tokens.background.primary,
            tokens.surface.default,
            tokens.surface.elevated,
            tokens.search.background,
            tokens.result.background,
        ] {
            let fg = if bg == tokens.search.background {
                tokens.search.text
            } else {
                tokens.text.primary
            };
            let ratio = fg.contrast_ratio(bg);
            if ratio < audit.min_primary_ratio {
                audit.min_primary_ratio = ratio;
            }
        }
        if !audit.min_primary_ratio.is_finite() {
            audit.min_primary_ratio = 7.0;
        }

        audit
    }

    fn ensure_fg(
        fg: &mut RgbaColor,
        bgs: &[RgbaColor],
        min_ratio: f64,
        fallback: RgbaColor,
        name: &str,
        audit: &mut ContrastAudit,
    ) {
        let min_existing = bgs
            .iter()
            .map(|bg| fg.contrast_ratio(*bg))
            .fold(f64::INFINITY, f64::min);
        if min_existing >= min_ratio {
            return;
        }

        if let Some(adjusted) = Self::tune_lightness_for_contrast(*fg, bgs, min_ratio) {
            *fg = adjusted;
            audit.adjusted_tokens += 1;
            audit.notes.push(format!(
                "Adjusted {name} for WCAG contrast >= {min_ratio:.1}:1"
            ));
            return;
        }

        // Fallback to original theme token if hue-preserving step couldn't satisfy all backgrounds
        let fb_min = bgs
            .iter()
            .map(|bg| fallback.contrast_ratio(*bg))
            .fold(f64::INFINITY, f64::min);
        if fb_min > min_existing {
            *fg = fallback;
            audit.adjusted_tokens += 1;
            audit.notes.push(format!(
                "Restored {name} to base theme token to preserve readability"
            ));
        }
    }

    fn tune_lightness_for_contrast(
        fg: RgbaColor,
        bgs: &[RgbaColor],
        min_ratio: f64,
    ) -> Option<RgbaColor> {
        let (h, s, orig_l) = fg.to_hsl();
        let avg_bg_lum =
            bgs.iter().map(|b| b.relative_luminance()).sum::<f64>() / (bgs.len().max(1) as f64);

        // Try moving towards lighter or darker endpoint depending on average background luminance
        let go_lighter = avg_bg_lum < 0.40;
        let mut best: Option<(f32, RgbaColor)> = None;

        for step in 1..=36 {
            let frac = step as f32 / 36.0;
            let l = if go_lighter {
                orig_l + (0.97 - orig_l) * frac
            } else {
                orig_l * (1.0 - frac) + 0.05 * frac
            };
            let candidate = RgbaColor::from_hsl(h, s * (1.0 - frac * 0.25), l, fg.a);
            let worst = bgs
                .iter()
                .map(|bg| candidate.contrast_ratio(*bg))
                .fold(f64::INFINITY, f64::min);
            if worst >= min_ratio {
                best = Some(((l - orig_l).abs(), candidate));
                break;
            }
        }

        if let Some((_, c)) = best {
            return Some(c);
        }

        // Also check pure crisp ink endpoints (nearly white / nearly black) preserving minimal tint
        for endpoint in [
            RgbaColor::rgb(255, 255, 255),
            RgbaColor::rgb(12, 12, 12),
            RgbaColor::from_hsl(h, (s * 0.15).min(0.15), 0.96, fg.a),
            RgbaColor::from_hsl(h, (s * 0.15).min(0.15), 0.08, fg.a),
        ] {
            let candidate = endpoint.with_alpha(fg.a);
            let worst = bgs
                .iter()
                .map(|bg| candidate.contrast_ratio(*bg))
                .fold(f64::INFINITY, f64::min);
            if worst >= min_ratio {
                return Some(candidate);
            }
        }

        None
    }
}
