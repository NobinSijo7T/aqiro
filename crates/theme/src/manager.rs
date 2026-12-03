use crate::adaptive::{AdaptivePaletteGenerator, AdaptiveResult};
use crate::definition::ThemeDefinition;
use crate::palette_extractor::{ExtractedWallpaperPalette, extract_palette_from_image_path};
use crate::registry::ThemeRegistry;
use crate::tokens::{ThemeError, ThemeTokens};
use aqiro_core::{AdaptiveIntensity, AdaptiveScope, AppearanceConfig, ThemeMode};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AdaptiveCacheKey {
    source_key: String,
    theme_id: String,
    is_dark: bool,
    intensity: AdaptiveIntensity,
    scope: AdaptiveScope,
}

pub struct ThemeManager {
    pub registry: ThemeRegistry,
    palette_cache: HashMap<String, ExtractedWallpaperPalette>,
    derived_cache: HashMap<AdaptiveCacheKey, AdaptiveResult>,
    anim_from: Option<ThemeTokens>,
    anim_target: Option<ThemeTokens>,
    anim_start: Option<Instant>,
    last_resolved_key: Option<(String, bool, bool)>,
}

impl ThemeManager {
    pub fn new(registry: ThemeRegistry) -> Self {
        Self {
            registry,
            palette_cache: HashMap::new(),
            derived_cache: HashMap::new(),
            anim_from: None,
            anim_target: None,
            anim_start: None,
            last_resolved_key: None,
        }
    }

    pub fn active_definition(&self, config: &AppearanceConfig) -> &ThemeDefinition {
        self.registry.get(&config.active_theme_id)
    }

    pub fn resolve_is_dark(config: &AppearanceConfig, system_is_dark: bool) -> bool {
        match config.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => system_is_dark,
        }
    }

    pub fn resolve_base_tokens(
        &self,
        config: &AppearanceConfig,
        system_is_dark: bool,
    ) -> ThemeTokens {
        let is_dark = Self::resolve_is_dark(config, system_is_dark);
        let def = self.active_definition(config);
        let mut tokens = def.resolve_variant(is_dark).clone();

        // Apply custom user accent override only when classic theme + custom hex was explicitly picked
        if def.id == "aqiro_classic"
            && !config.accent_color.eq_ignore_ascii_case("#1E1E1E")
            && let Ok(custom_acc) = crate::tokens::RgbaColor::from_hex(&config.accent_color)
        {
            tokens.accent.primary = custom_acc;
            tokens.text.accent = custom_acc;
            tokens.search.icon = custom_acc;
            tokens.border.focus = custom_acc;
        }

        let mut effective_opacity = config.opacity.clamp(0.50, 1.0);
        if config.enable_windows_backdrop && effective_opacity > 0.84 {
            // Let Windows 11 Mica / Acrylic DWM material composite through the canvas.
            effective_opacity = if config.blur_intensity >= 0.45 {
                0.68
            } else {
                0.78
            };
        }
        let alpha = (effective_opacity * 255.0).round() as u8;
        tokens.effect.opacity = effective_opacity;
        tokens.effect.blur = config.blur_intensity.clamp(0.0, 1.0) * 16.0;
        tokens.effect.corner_radius = config.border_radius.clamp(0.0, 24.0);
        tokens.background.primary = tokens.background.primary.with_alpha(alpha);
        tokens
    }

    pub fn extract_cached_palette(
        &mut self,
        image_path: &Path,
        source_key: &str,
    ) -> Result<ExtractedWallpaperPalette, ThemeError> {
        if let Some(cached) = self.palette_cache.get(source_key) {
            return Ok(cached.clone());
        }
        let extracted = extract_palette_from_image_path(image_path)?;
        if self.palette_cache.len() > 8 {
            self.palette_cache.clear();
        }
        self.palette_cache
            .insert(source_key.to_string(), extracted.clone());
        Ok(extracted)
    }

    pub fn generate_adaptive(
        &mut self,
        config: &AppearanceConfig,
        system_is_dark: bool,
        extracted: &ExtractedWallpaperPalette,
        source_key: &str,
        source_label: &str,
    ) -> AdaptiveResult {
        let base = self.resolve_base_tokens(config, system_is_dark);
        let cache_key = AdaptiveCacheKey {
            source_key: source_key.to_string(),
            theme_id: config.active_theme_id.clone(),
            is_dark: base.is_dark,
            intensity: config.adaptive.intensity,
            scope: config.adaptive.scope,
        };
        if let Some(cached) = self.derived_cache.get(&cache_key) {
            return cached.clone();
        }
        let mut generated = AdaptivePaletteGenerator::generate(
            &base,
            extracted,
            source_key,
            source_label,
            config.adaptive.intensity,
            config.adaptive.scope,
        );
        // Apply user wallpaper tint multiplier cleanly
        if config.adaptive.scope != AdaptiveScope::UiColorsOnly {
            let tint_a = ((f32::from(generated.tokens.background.wallpaper_tint.a) / 42.0)
                * config.wallpaper_tint_strength.clamp(0.0, 0.5)
                * 255.0)
                .round()
                .clamp(0.0, 128.0) as u8;
            generated.tokens.background.wallpaper_tint = generated
                .tokens
                .background
                .wallpaper_tint
                .with_alpha(tint_a);
        }
        if self.derived_cache.len() > 24 {
            self.derived_cache.clear();
        }
        self.derived_cache.insert(cache_key, generated.clone());
        generated
    }

    pub fn invalidate_derived_cache(&mut self) {
        self.derived_cache.clear();
    }

    /// Returns smoothly transitioned `ThemeTokens` and whether another animation frame is active.
    pub fn sample_animated_tokens(
        &mut self,
        target: ThemeTokens,
        theme_key: (String, bool, bool),
        animate: bool,
    ) -> (ThemeTokens, bool) {
        if !animate {
            self.anim_from = None;
            self.anim_target = Some(target.clone());
            self.anim_start = None;
            self.last_resolved_key = Some(theme_key);
            return (target, false);
        }

        if self.last_resolved_key.as_ref() != Some(&theme_key) {
            let prev = self.current_snapshot().unwrap_or_else(|| target.clone());
            self.anim_from = Some(prev);
            self.anim_target = Some(target.clone());
            self.anim_start = Some(Instant::now());
            self.last_resolved_key = Some(theme_key);
        } else if self.anim_target.as_ref() != Some(&target) {
            let prev = self.current_snapshot().unwrap_or_else(|| target.clone());
            self.anim_from = Some(prev);
            self.anim_target = Some(target.clone());
            self.anim_start = Some(Instant::now());
        }

        if let (Some(from), Some(to), Some(started)) =
            (&self.anim_from, &self.anim_target, self.anim_start)
        {
            let dur = to.motion.duration_normal.max(0.08);
            let raw_t = (started.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - raw_t).powi(3);
            let interpolated = from.lerp(to, eased);
            if raw_t >= 1.0 {
                self.anim_from = None;
                self.anim_start = None;
                (to.clone(), false)
            } else {
                (interpolated, true)
            }
        } else {
            (target, false)
        }
    }

    fn current_snapshot(&self) -> Option<ThemeTokens> {
        if let (Some(from), Some(to), Some(started)) =
            (&self.anim_from, &self.anim_target, self.anim_start)
        {
            let dur = to.motion.duration_normal.max(0.08);
            let raw_t = (started.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - raw_t).powi(3);
            Some(from.lerp(to, eased))
        } else {
            self.anim_target.clone()
        }
    }
}
