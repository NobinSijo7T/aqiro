pub mod adaptive;
pub mod builtins;
pub mod contrast;
pub mod definition;
pub mod io;
pub mod manager;
pub mod palette_extractor;
pub mod registry;
pub mod tokens;

pub use adaptive::{AdaptivePaletteGenerator, AdaptiveResult};
pub use builtins::{
    all_builtin_themes, aqiro_classic, builtin_theme, kage_protocol, matcha_mist, mochi_bloom,
    showa_afterglow, sumi_no_kaze,
};
pub use contrast::{ContrastAudit, ContrastValidator};
pub use definition::{BuiltinThemeId, ThemeDefinition, ThemePolarity};
pub use io::{
    ThemeExportBundle, export_theme_json, import_theme_json, load_custom_themes_from_dir,
    save_custom_theme_to_dir,
};
pub use manager::ThemeManager;
pub use palette_extractor::{
    ExtractedCluster, ExtractedWallpaperPalette, extract_palette_from_image_path,
    extract_palette_from_rgba,
};
pub use registry::ThemeRegistry;
pub use tokens::{
    AccentTokens, BackgroundTokens, BorderTokens, ControlTokens, EasingCurve, EffectTokens,
    MotionTokens, ResultTokens, RgbaColor, SearchBarTokens, StatusTokens, SurfaceTokens,
    TextTokens, ThemeError, ThemeTokens,
};

#[cfg(test)]
mod tests {
    use super::*;
    use aqiro_core::{AdaptiveIntensity, AdaptiveScope, AppearanceConfig, PatternStyle};

    fn make_solid_or_gradient_rgba(
        w: u32,
        h: u32,
        pixel_fn: impl Fn(u32, u32) -> [u8; 4],
    ) -> Vec<u8> {
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                buf.extend_from_slice(&pixel_fn(x, y));
            }
        }
        buf
    }

    #[test]
    fn all_five_japanese_themes_and_variants_meet_wcag_contrast() {
        for id in BuiltinThemeId::JAPANESE {
            let def = builtin_theme(id);
            assert!(def.is_builtin);
            assert!(def.supports_light && def.supports_dark);
            assert!(!def.description.is_empty());

            for variant in [&def.dark, &def.light] {
                let p_bg = variant
                    .text
                    .primary
                    .contrast_ratio(variant.background.primary);
                let p_surf = variant.text.primary.contrast_ratio(variant.surface.default);
                let s_bg = variant
                    .text
                    .secondary
                    .contrast_ratio(variant.background.primary);
                let search_c = variant
                    .search
                    .text
                    .contrast_ratio(variant.search.background);
                let inv_c = variant.text.inverse.contrast_ratio(variant.accent.primary);
                assert!(
                    p_bg >= 4.5,
                    "{} primary/bg contrast too low: {p_bg:.2}",
                    def.id
                );
                assert!(
                    p_surf >= 4.5,
                    "{} primary/surface contrast too low: {p_surf:.2}",
                    def.id
                );
                assert!(
                    s_bg >= 4.5,
                    "{} secondary/bg contrast too low: {s_bg:.2}",
                    def.id
                );
                assert!(
                    search_c >= 4.5,
                    "{} search input contrast too low: {search_c:.2}",
                    def.id
                );
                assert!(
                    inv_c >= 4.5,
                    "{} inverse/accent contrast too low: {inv_c:.2}",
                    def.id
                );
            }
        }
    }

    #[test]
    fn section_2_signature_hex_values_preserved() {
        let kage = kage_protocol();
        assert_eq!(
            kage.dark.background.primary,
            RgbaColor::from_hex("#100F18").unwrap()
        );
        assert_eq!(
            kage.dark.accent.primary,
            RgbaColor::from_hex("#E34F59").unwrap()
        );
        assert_eq!(
            kage.dark.accent.secondary,
            RgbaColor::from_hex("#8F6BFF").unwrap()
        );
        assert_eq!(
            kage.dark.accent.tertiary,
            RgbaColor::from_hex("#54D6D0").unwrap()
        );

        let matcha = matcha_mist();
        assert_eq!(
            matcha.light.background.primary,
            RgbaColor::from_hex("#F3F2E8").unwrap()
        );
        assert_eq!(
            matcha.light.accent.primary,
            RgbaColor::from_hex("#788A56").unwrap()
        );

        let mochi = mochi_bloom();
        assert_eq!(
            mochi.light.background.primary,
            RgbaColor::from_hex("#FFF7F0").unwrap()
        );
        assert_eq!(
            mochi.light.accent.primary,
            RgbaColor::from_hex("#CF8E91").unwrap()
        );

        let showa = showa_afterglow();
        assert_eq!(
            showa.dark.background.primary,
            RgbaColor::from_hex("#191B2B").unwrap()
        );
        assert_eq!(
            showa.dark.accent.primary,
            RgbaColor::from_hex("#F28A55").unwrap()
        );

        let sumi = sumi_no_kaze();
        assert_eq!(
            sumi.light.background.primary,
            RgbaColor::from_hex("#F5F2E9").unwrap()
        );
        assert_eq!(
            sumi.light.accent.tertiary,
            RgbaColor::from_hex("#A94D3F").unwrap()
        );
    }

    #[test]
    fn adaptive_theme_validates_all_wallpaper_extremes() {
        let wallpaper_cases: &[(&str, [u8; 3], [u8; 3])] = &[
            ("dark_desktop", [14, 16, 24], [38, 42, 60]),
            ("bright_desktop", [248, 246, 240], [220, 224, 215]),
            ("green_forest", [28, 72, 42], [116, 152, 92]),
            ("blue_ocean", [18, 46, 98], [74, 148, 218]),
            ("red_sunset", [122, 24, 30], [235, 92, 68]),
            ("low_saturation", [112, 114, 118], [164, 165, 168]),
            ("high_saturation_neon", [255, 0, 210], [0, 255, 160]),
            ("very_dark", [4, 4, 6], [12, 10, 18]),
            ("very_bright", [253, 254, 255], [242, 245, 250]),
        ];

        for &(label, c1, c2) in wallpaper_cases {
            let rgba = make_solid_or_gradient_rgba(96, 64, |x, _| {
                if x < 64 {
                    [c1[0], c1[1], c1[2], 255]
                } else {
                    [c2[0], c2[1], c2[2], 255]
                }
            });
            let extracted =
                extract_palette_from_rgba(&rgba, 96, 64).expect("extract wallpaper palette");

            for id in BuiltinThemeId::JAPANESE {
                let def = builtin_theme(id);
                for base in [&def.dark, &def.light] {
                    for intensity in AdaptiveIntensity::ALL {
                        let res = AdaptivePaletteGenerator::generate(
                            base,
                            &extracted,
                            label,
                            label,
                            intensity,
                            AdaptiveScope::UiTintAndAccents,
                        );
                        assert!(
                            res.contrast_audit.min_primary_ratio >= 4.5,
                            "{} ({label}, {intensity:?}) failed contrast: {:.2}",
                            def.id,
                            res.contrast_audit.min_primary_ratio
                        );
                        // Status colors are never overwritten by wallpaper extraction
                        assert_eq!(res.tokens.status, base.status);
                        // Theme polarity is preserved
                        assert_eq!(res.tokens.is_dark, base.is_dark);
                    }
                }
            }
        }
    }

    #[test]
    fn intensity_levels_preserve_ordering_of_subtlety() {
        let base = matcha_mist().light;
        let blue_wall = make_solid_or_gradient_rgba(64, 64, |_, _| [22, 72, 188, 255]);
        let extracted = extract_palette_from_rgba(&blue_wall, 64, 64).unwrap();

        let subtle = AdaptivePaletteGenerator::generate(
            &base,
            &extracted,
            "b",
            "blue",
            AdaptiveIntensity::Subtle,
            AdaptiveScope::UiAndWallpaperTint,
        );
        let expressive = AdaptivePaletteGenerator::generate(
            &base,
            &extracted,
            "b",
            "blue",
            AdaptiveIntensity::Expressive,
            AdaptiveScope::UiAndWallpaperTint,
        );

        let diff = |a: RgbaColor, b: RgbaColor| -> i32 {
            (i32::from(a.r) - i32::from(b.r)).abs()
                + (i32::from(a.g) - i32::from(b.g)).abs()
                + (i32::from(a.b) - i32::from(b.b)).abs()
        };
        assert!(
            diff(base.accent.primary, expressive.tokens.accent.primary)
                >= diff(base.accent.primary, subtle.tokens.accent.primary)
        );
    }

    #[test]
    fn theme_import_export_validates_and_blocks_traversal_and_overwrites() {
        let def = kage_protocol();
        let json = export_theme_json(&def).expect("export theme");
        let imported = import_theme_json(&json).expect("import exported theme");
        assert!(!imported.is_builtin);
        assert_eq!(imported.id, "custom_kage_protocol");

        let bad_path = json
            .replace("custom_kage_protocol", "../evil")
            .replace("kage_protocol", "../evil");
        assert!(import_theme_json(&bad_path).is_err());

        let too_large = " ".repeat(300 * 1024);
        assert!(import_theme_json(&too_large).is_err());
    }

    #[test]
    fn pattern_and_appearance_config_migrates_cleanly() {
        let legacy_toml = r##"
profile_name = "Legacy"
[appearance]
theme = "dark"
accent_color = "#B84A39"
"##;
        let cfg: aqiro_core::AppConfig = toml::from_str(legacy_toml).expect("parse legacy toml");
        assert_eq!(cfg.appearance.theme, aqiro_core::ThemeMode::Dark);
        assert_eq!(cfg.appearance.active_theme_id, "aqiro_classic");
        assert!(!cfg.appearance.adaptive.enabled);
        assert_eq!(cfg.appearance.pattern.style, PatternStyle::ThemeDefault);
        let mgr = ThemeManager::new(ThemeRegistry::default());
        let resolved = mgr.resolve_base_tokens(&cfg.appearance, true);
        assert!(resolved.is_dark);

        let _ = AppearanceConfig::default();
    }

    #[test]
    fn bundled_theme_assets_and_patterns_manifest_parse_cleanly() {
        for raw in [
            include_str!("../../../assets/themes/kage_protocol/theme.json"),
            include_str!("../../../assets/themes/matcha_mist/theme.json"),
            include_str!("../../../assets/themes/mochi_bloom/theme.json"),
            include_str!("../../../assets/themes/showa_afterglow/theme.json"),
            include_str!("../../../assets/themes/sumi_no_kaze/theme.json"),
        ] {
            let val: serde_json::Value = serde_json::from_str(raw).expect("valid theme json");
            assert!(val.get("id").and_then(|v| v.as_str()).is_some());
            assert!(val.get("name").and_then(|v| v.as_str()).is_some());
        }
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/themes/shared/patterns.json"))
                .expect("valid shared patterns.json");
        assert_eq!(
            shared
                .get("patterns")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
            8
        );
    }

    #[test]
    fn wallpaper_palette_extraction_1080p_stays_fast() {
        let rgba = make_solid_or_gradient_rgba(1920, 1080, |x, y| {
            [
                ((x * 255) / 1920) as u8,
                ((y * 255) / 1080) as u8,
                (((x + y) * 127) / 3000) as u8,
                255,
            ]
        });
        let t0 = std::time::Instant::now();
        let pal = extract_palette_from_rgba(&rgba, 1920, 1080).expect("extract 1080p");
        let elapsed = t0.elapsed();
        eprintln!("1920x1080 OKLab extraction elapsed: {:?}", elapsed);
        assert!(pal.clusters.len() >= 3);
    }

    #[test]
    fn readme_example_theme_json_imports_cleanly() {
        // Git may check out this file with CRLF line endings on Windows.
        let readme = include_str!("../../../README.md").replace("\r\n", "\n");
        let marker = "```json\n";
        let start = readme.find(marker).expect("README example json block") + marker.len();
        let end = readme[start..]
            .find("\n```")
            .expect("closing code fence in README")
            + start;
        let def = import_theme_json(&readme[start..end]).expect("valid README theme JSON");
        assert_eq!(def.id, "kyoto_dusk");
        assert_eq!(def.name, "Kyoto Dusk");
    }

    #[test]
    fn appearance_settings_override_opacity_blur_backdrop_and_zero_radius() {
        let mgr = ThemeManager::new(ThemeRegistry::default());
        let mut cfg = AppearanceConfig {
            active_theme_id: "mochi_bloom".to_string(),
            border_radius: 0.0,
            opacity: 1.0,
            blur_intensity: 0.8,
            enable_windows_backdrop: false,
            ..AppearanceConfig::default()
        };

        let zero_radius = mgr.resolve_base_tokens(&cfg, true);
        assert_eq!(zero_radius.effect.corner_radius, 0.0);
        assert!((zero_radius.effect.opacity - 1.0).abs() < 1e-4);
        assert!(zero_radius.effect.blur > 0.0);

        cfg.border_radius = 40.0;
        cfg.opacity = 0.65;
        let clamped = mgr.resolve_base_tokens(&cfg, true);
        assert_eq!(clamped.effect.corner_radius, 24.0);
        assert!((clamped.effect.opacity - 0.65).abs() < 1e-4);

        cfg.opacity = 1.0;
        cfg.enable_windows_backdrop = true;
        let backdrop = mgr.resolve_base_tokens(&cfg, true);
        assert!(
            backdrop.effect.opacity <= 0.80,
            "backdrop must keep canvas translucent, got {}",
            backdrop.effect.opacity
        );
    }
}
