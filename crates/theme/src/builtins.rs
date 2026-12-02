use crate::contrast::ContrastValidator;
use crate::definition::{BuiltinThemeId, ThemeDefinition, ThemePolarity};
use crate::tokens::{
    AccentTokens, BackgroundTokens, BorderTokens, ControlTokens, EasingCurve, EffectTokens,
    MotionTokens, ResultTokens, RgbaColor, SearchBarTokens, StatusTokens, SurfaceTokens,
    TextTokens, ThemeTokens,
};
use aqiro_core::PatternStyle;

fn hx(s: &str) -> RgbaColor {
    RgbaColor::from_hex(s).expect("valid built-in hex")
}

fn standard_status(is_dark: bool) -> StatusTokens {
    if is_dark {
        StatusTokens {
            error: hx("#E56B6F"),
            warning: hx("#E9B872"),
            success: hx("#6AC490"),
            info: hx("#6CA8E8"),
        }
    } else {
        StatusTokens {
            error: hx("#B33A3A"),
            warning: hx("#A86C1D"),
            success: hx("#2E7D4F"),
            info: hx("#2A62A8"),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tokens(
    is_dark: bool,
    bg_primary: &str,
    bg_secondary: &str,
    surface: &str,
    elevated: &str,
    accent_primary: &str,
    accent_secondary: &str,
    accent_tertiary: &str,
    text_primary: &str,
    text_secondary: &str,
    border_default: &str,
    corner_radius: f32,
    motion: MotionTokens,
) -> ThemeTokens {
    let bg_p = hx(bg_primary);
    let bg_s = hx(bg_secondary);
    let surf = hx(surface);
    let elev = hx(elevated);
    let acc1 = hx(accent_primary);
    let acc2 = hx(accent_secondary);
    let acc3 = hx(accent_tertiary);
    let txt1 = hx(text_primary);
    let txt2 = hx(text_secondary);
    let brd = hx(border_default);

    let bg_ter = surf.mix_rgb(elev, 0.45);
    let overlay = bg_p.with_alpha(if is_dark { 235 } else { 242 });
    let hover = surf.mix_rgb(elev, 0.72);
    let selected = surf.mix_rgb(acc1, if is_dark { 0.24 } else { 0.16 });
    let active = surf.mix_rgb(acc1, if is_dark { 0.34 } else { 0.24 });
    let disabled = bg_s.mix_rgb(surf, 0.50);
    let muted = txt2.mix_rgb(bg_p, 0.22);

    // Ensure inverse ink contrasts crisply on accent_primary
    let light_ink = hx("#FFFFFF");
    let dark_ink = hx("#181818");
    let inverse = if light_ink.contrast_ratio(acc1) >= dark_ink.contrast_ratio(acc1) {
        light_ink
    } else {
        dark_ink
    };

    let border_subtle = brd.mix_rgb(bg_p, 0.45);
    let text_accent = if is_dark {
        acc1.mix_rgb(txt1, 0.15)
    } else {
        acc1
    };

    let mut tokens = ThemeTokens {
        is_dark,
        background: BackgroundTokens {
            primary: bg_p,
            secondary: bg_s,
            tertiary: bg_ter,
            overlay,
            wallpaper_tint: RgbaColor::rgba(0, 0, 0, 0),
        },
        surface: SurfaceTokens {
            default: surf,
            elevated: elev,
            hover,
            active,
            selected,
            disabled,
        },
        text: TextTokens {
            primary: txt1,
            secondary: txt2,
            muted,
            inverse,
            accent: text_accent,
        },
        accent: AccentTokens {
            primary: acc1,
            secondary: acc2,
            tertiary: acc3,
            subtle: acc1.with_alpha(if is_dark { 48 } else { 36 }),
        },
        border: BorderTokens {
            default: brd,
            subtle: border_subtle,
            focus: acc1,
            active: acc1,
        },
        control: ControlTokens {
            background: elev,
            hover,
            active: acc1,
            disabled,
            focus: acc1,
        },
        search: SearchBarTokens {
            background: bg_s,
            border: brd,
            text: txt1,
            placeholder: muted,
            icon: acc1,
            focus: acc1,
            selection: acc1.with_alpha(52),
        },
        result: ResultTokens {
            background: surf,
            hover,
            selected,
            title: txt1,
            description: txt2,
            icon_background: elev,
        },
        effect: EffectTokens {
            shadow: RgbaColor::rgba(0, 0, 0, if is_dark { 96 } else { 28 }),
            blur: if is_dark { 8.0 } else { 4.0 },
            glow: acc1.with_alpha(if is_dark { 64 } else { 32 }),
            opacity: 1.0,
            corner_radius,
            capsule_radius: 20.0,
        },
        motion,
        status: standard_status(is_dark),
    };

    let fallback = tokens.clone();
    ContrastValidator::validate_and_fix(&mut tokens, &fallback);
    tokens
}

pub fn builtin_theme(id: BuiltinThemeId) -> ThemeDefinition {
    match id {
        BuiltinThemeId::KageProtocol => kage_protocol(),
        BuiltinThemeId::MatchaMist => matcha_mist(),
        BuiltinThemeId::MochiBloom => mochi_bloom(),
        BuiltinThemeId::ShowaAfterglow => showa_afterglow(),
        BuiltinThemeId::SumiNoKaze => sumi_no_kaze(),
        BuiltinThemeId::AqiroClassic => aqiro_classic(),
    }
}

pub fn all_builtin_themes() -> Vec<ThemeDefinition> {
    BuiltinThemeId::ALL.into_iter().map(builtin_theme).collect()
}

pub fn kage_protocol() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.09,
        duration_normal: 0.16,
        duration_slow: 0.24,
        easing_standard: EasingCurve::QuartOut,
        easing_enter: EasingCurve::QuartOut,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "kage_protocol".to_string(),
        name: "Kage Protocol".to_string(),
        subtitle: "Cyberpunk Samurai".to_string(),
        description: "Precision meets the neon night.".to_string(),
        default_polarity: ThemePolarity::Dark,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::Brushstroke,
        default_pattern_opacity: 0.11,
        adaptive_compatible: true,
        is_builtin: true,
        dark: build_tokens(
            true,
            "#100F18",
            "#191725",
            "#211F30",
            "#29273A",
            "#E34F59",
            "#8F6BFF",
            "#54D6D0",
            "#F3EDF1",
            "#A7A0B3",
            "#383348",
            2.0,
            motion.clone(),
        ),
        light: build_tokens(
            false, "#F4F2F8", "#EAE6F2", "#E1DCEB", "#FAF9FD", "#C93642", "#6846D6", "#157E7A",
            "#1A1726", "#5B556B", "#C9C3D8", 2.0, motion,
        ),
    }
}

pub fn matcha_mist() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.14,
        duration_normal: 0.25,
        duration_slow: 0.36,
        easing_standard: EasingCurve::CubicOut,
        easing_enter: EasingCurve::CubicOut,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "matcha_mist".to_string(),
        name: "Matcha Mist".to_string(),
        subtitle: "Japanese Tea Garden".to_string(),
        description: "Find clarity in the quiet.".to_string(),
        default_polarity: ThemePolarity::Light,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::Seigaiha,
        default_pattern_opacity: 0.12,
        adaptive_compatible: true,
        is_builtin: true,
        light: build_tokens(
            false,
            "#F3F2E8",
            "#E9E9DC",
            "#E1E5D5",
            "#F9F8F0",
            "#788A56",
            "#A6B58A",
            "#394A36",
            "#292F27",
            "#73796A",
            "#D1D4C5",
            8.0,
            motion.clone(),
        ),
        dark: build_tokens(
            true, "#151A14", "#1D241C", "#242D22", "#2C3629", "#8FA668", "#B1C194", "#648557",
            "#ECECE0", "#A0A897", "#374234", 8.0, motion,
        ),
    }
}

pub fn mochi_bloom() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.13,
        duration_normal: 0.22,
        duration_slow: 0.32,
        easing_standard: EasingCurve::SoftSpring,
        easing_enter: EasingCurve::SoftSpring,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "mochi_bloom".to_string(),
        name: "Mochi Bloom".to_string(),
        subtitle: "Soft Japanese Minimalism".to_string(),
        description: "A softer way to find everything.".to_string(),
        default_polarity: ThemePolarity::Light,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::MochiCircles,
        default_pattern_opacity: 0.14,
        adaptive_compatible: true,
        is_builtin: true,
        light: build_tokens(
            false,
            "#FFF7F0",
            "#F8EDE5",
            "#F4E3E0",
            "#FFFCF8",
            "#CF8E91",
            "#D9B8AA",
            "#B7ADD1",
            "#423532",
            "#93807A",
            "#E9D8D0",
            12.0,
            motion.clone(),
        ),
        dark: build_tokens(
            true, "#1E181A", "#271F22", "#31272B", "#3B2F34", "#DB979B", "#C8A496", "#B7ADD1",
            "#FAF0EA", "#BEA9A3", "#4C3D42", 12.0, motion,
        ),
    }
}

pub fn showa_afterglow() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.11,
        duration_normal: 0.20,
        duration_slow: 0.30,
        easing_standard: EasingCurve::CubicOut,
        easing_enter: EasingCurve::QuartOut,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "showa_afterglow".to_string(),
        name: "Shōwa Afterglow".to_string(),
        subtitle: "Retro / Nostalgic Japan".to_string(),
        description: "Search through a timeless digital world.".to_string(),
        default_polarity: ThemePolarity::Dark,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::RetroGrid,
        default_pattern_opacity: 0.12,
        adaptive_compatible: true,
        is_builtin: true,
        dark: build_tokens(
            true,
            "#191B2B",
            "#25283B",
            "#303248",
            "#393D52",
            "#F28A55",
            "#D46C64",
            "#72A8A0",
            "#F6E8D6",
            "#B7AD9F",
            "#46475B",
            4.0,
            motion.clone(),
        ),
        light: build_tokens(
            false, "#F7EFE2", "#EDE2D0", "#E3D5BF", "#FCF8F0", "#B54B1B", "#9C403A", "#396E68",
            "#1F2235", "#6A6358", "#D0C3AE", 4.0, motion,
        ),
    }
}

pub fn sumi_no_kaze() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.15,
        duration_normal: 0.26,
        duration_slow: 0.38,
        easing_standard: EasingCurve::CubicOut,
        easing_enter: EasingCurve::CubicOut,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "sumi_no_kaze".to_string(),
        name: "Sumi no Kaze".to_string(),
        subtitle: "Japanese Ink Wash Painting".to_string(),
        description: "Less noise. More clarity.".to_string(),
        default_polarity: ThemePolarity::Light,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::InkWash,
        default_pattern_opacity: 0.13,
        adaptive_compatible: true,
        is_builtin: true,
        light: build_tokens(
            false,
            "#F5F2E9",
            "#E9E5DA",
            "#EDEAE2",
            "#FAF9F4",
            "#46443E",
            "#89857A",
            "#A94D3F",
            "#292824",
            "#77736B",
            "#D8D3C8",
            0.0,
            motion.clone(),
        ),
        dark: build_tokens(
            true, "#161513", "#1F1D1A", "#272521", "#302D28", "#A94D3F", "#89857A", "#C9BFB0",
            "#F0EDE3", "#A19C92", "#3C3831", 0.0, motion,
        ),
    }
}

pub fn aqiro_classic() -> ThemeDefinition {
    let motion = MotionTokens {
        duration_fast: 0.11,
        duration_normal: 0.18,
        duration_slow: 0.28,
        easing_standard: EasingCurve::CubicOut,
        easing_enter: EasingCurve::CubicOut,
        easing_exit: EasingCurve::CubicOut,
    };
    ThemeDefinition {
        id: "aqiro_classic".to_string(),
        name: "AQIRO Editorial".to_string(),
        subtitle: "Classic Paper & Charcoal".to_string(),
        description: "Material meets monument.".to_string(),
        default_polarity: ThemePolarity::Light,
        supports_light: true,
        supports_dark: true,
        default_pattern: PatternStyle::PaperGrain,
        default_pattern_opacity: 0.08,
        adaptive_compatible: true,
        is_builtin: true,
        light: build_tokens(
            false,
            "#FBF9F3",
            "#F2ECE1",
            "#F2ECE1",
            "#FFFFFF",
            "#1E1E1E",
            "#B8472A",
            "#B98A5C",
            "#1E1E1E",
            "#605950",
            "#1E1E1E",
            0.0,
            motion.clone(),
        ),
        dark: build_tokens(
            true, "#1E1E1E", "#121212", "#262320", "#2C2B29", "#CE5E3E", "#B98A5C", "#FBF9F3",
            "#FBF9F3", "#B0AAA0", "#4A4742", 0.0, motion,
        ),
    }
}
