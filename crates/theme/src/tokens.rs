use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("invalid color hex '{0}'")]
    InvalidHex(String),
    #[error("invalid theme definition: {0}")]
    InvalidTheme(String),
    #[error("wallpaper unavailable or unreadable: {0}")]
    WallpaperIo(String),
    #[error("failed to decode wallpaper image: {0}")]
    ImageDecode(String),
    #[error("theme serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(raw: &str) -> Result<Self, ThemeError> {
        let hex = raw.trim().trim_start_matches('#');
        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                let g = u8::from_str_radix(&hex[2..4], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                let b = u8::from_str_radix(&hex[4..6], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                Ok(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                let g = u8::from_str_radix(&hex[2..4], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                let b = u8::from_str_radix(&hex[4..6], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                let a = u8::from_str_radix(&hex[6..8], 16)
                    .map_err(|_| ThemeError::InvalidHex(raw.to_string()))?;
                Ok(Self::rgba(r, g, b, a))
            }
            _ => Err(ThemeError::InvalidHex(raw.to_string())),
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a,
        }
    }

    pub fn with_alpha_f32(self, alpha: f32) -> Self {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.with_alpha(a)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
            a: mix(self.a, other.a),
        }
    }

    pub fn mix_rgb(self, other: Self, t: f32) -> Self {
        let mixed = self.lerp(other, t);
        mixed.with_alpha(self.a)
    }

    pub fn relative_luminance(self) -> f64 {
        fn channel(c: u8) -> f64 {
            let s = f64::from(c) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Approximate sRGB -> HSL `(h in 0..1, s in 0..1, l in 0..1)`.
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let r = f32::from(self.r) / 255.0;
        let g = f32::from(self.g) / 255.0;
        let b = f32::from(self.b) / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d <= 1e-6 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - r).abs() < 1e-6 {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() < 1e-6 {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h /= 6.0;
        (h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
    }

    pub fn from_hsl(h: f32, s: f32, l: f32, a: u8) -> Self {
        let h = h.rem_euclid(1.0);
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        if s <= 1e-6 {
            let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
            return Self::rgba(v, v, v, a);
        }
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue_to_rgb = |t: f32| -> f32 {
            let t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        Self::rgba(
            (hue_to_rgb(h + 1.0 / 3.0) * 255.0).round() as u8,
            (hue_to_rgb(h) * 255.0).round() as u8,
            (hue_to_rgb(h - 1.0 / 3.0) * 255.0).round() as u8,
            a,
        )
    }

    /// Composite translucent overlay color on top of an opaque background.
    pub fn composite_over(self, bg: Self) -> Self {
        let alpha = f32::from(self.a) / 255.0;
        bg.mix_rgb(self, alpha).with_alpha(255)
    }
}

impl TryFrom<String> for RgbaColor {
    type Error = ThemeError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_hex(&value)
    }
}

impl From<RgbaColor> for String {
    fn from(c: RgbaColor) -> Self {
        c.to_hex()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundTokens {
    pub primary: RgbaColor,
    pub secondary: RgbaColor,
    pub tertiary: RgbaColor,
    pub overlay: RgbaColor,
    pub wallpaper_tint: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceTokens {
    pub default: RgbaColor,
    pub elevated: RgbaColor,
    pub hover: RgbaColor,
    pub active: RgbaColor,
    pub selected: RgbaColor,
    pub disabled: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextTokens {
    pub primary: RgbaColor,
    pub secondary: RgbaColor,
    pub muted: RgbaColor,
    pub inverse: RgbaColor,
    pub accent: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccentTokens {
    pub primary: RgbaColor,
    pub secondary: RgbaColor,
    pub tertiary: RgbaColor,
    pub subtle: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BorderTokens {
    pub default: RgbaColor,
    pub subtle: RgbaColor,
    pub focus: RgbaColor,
    pub active: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlTokens {
    pub background: RgbaColor,
    pub hover: RgbaColor,
    pub active: RgbaColor,
    pub disabled: RgbaColor,
    pub focus: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchBarTokens {
    pub background: RgbaColor,
    pub border: RgbaColor,
    pub text: RgbaColor,
    pub placeholder: RgbaColor,
    pub icon: RgbaColor,
    pub focus: RgbaColor,
    pub selection: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultTokens {
    pub background: RgbaColor,
    pub hover: RgbaColor,
    pub selected: RgbaColor,
    pub title: RgbaColor,
    pub description: RgbaColor,
    pub icon_background: RgbaColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasingCurve {
    #[default]
    CubicOut,
    QuartOut,
    Linear,
    SoftSpring,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectTokens {
    pub shadow: RgbaColor,
    pub blur: f32,
    pub glow: RgbaColor,
    pub opacity: f32,
    pub corner_radius: f32,
    pub capsule_radius: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionTokens {
    pub duration_fast: f32,
    pub duration_normal: f32,
    pub duration_slow: f32,
    pub easing_standard: EasingCurve,
    pub easing_enter: EasingCurve,
    pub easing_exit: EasingCurve,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusTokens {
    pub error: RgbaColor,
    pub warning: RgbaColor,
    pub success: RgbaColor,
    pub info: RgbaColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub background: BackgroundTokens,
    pub surface: SurfaceTokens,
    pub text: TextTokens,
    pub accent: AccentTokens,
    pub border: BorderTokens,
    pub control: ControlTokens,
    pub search: SearchBarTokens,
    pub result: ResultTokens,
    pub effect: EffectTokens,
    pub motion: MotionTokens,
    pub status: StatusTokens,
}

impl ThemeTokens {
    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t >= 1.0 - 1e-4 {
            return target.clone();
        }
        if t <= 1e-4 {
            return self.clone();
        }
        let f_mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            is_dark: if t >= 0.5 {
                target.is_dark
            } else {
                self.is_dark
            },
            background: BackgroundTokens {
                primary: self.background.primary.lerp(target.background.primary, t),
                secondary: self
                    .background
                    .secondary
                    .lerp(target.background.secondary, t),
                tertiary: self.background.tertiary.lerp(target.background.tertiary, t),
                overlay: self.background.overlay.lerp(target.background.overlay, t),
                wallpaper_tint: self
                    .background
                    .wallpaper_tint
                    .lerp(target.background.wallpaper_tint, t),
            },
            surface: SurfaceTokens {
                default: self.surface.default.lerp(target.surface.default, t),
                elevated: self.surface.elevated.lerp(target.surface.elevated, t),
                hover: self.surface.hover.lerp(target.surface.hover, t),
                active: self.surface.active.lerp(target.surface.active, t),
                selected: self.surface.selected.lerp(target.surface.selected, t),
                disabled: self.surface.disabled.lerp(target.surface.disabled, t),
            },
            text: TextTokens {
                primary: self.text.primary.lerp(target.text.primary, t),
                secondary: self.text.secondary.lerp(target.text.secondary, t),
                muted: self.text.muted.lerp(target.text.muted, t),
                inverse: self.text.inverse.lerp(target.text.inverse, t),
                accent: self.text.accent.lerp(target.text.accent, t),
            },
            accent: AccentTokens {
                primary: self.accent.primary.lerp(target.accent.primary, t),
                secondary: self.accent.secondary.lerp(target.accent.secondary, t),
                tertiary: self.accent.tertiary.lerp(target.accent.tertiary, t),
                subtle: self.accent.subtle.lerp(target.accent.subtle, t),
            },
            border: BorderTokens {
                default: self.border.default.lerp(target.border.default, t),
                subtle: self.border.subtle.lerp(target.border.subtle, t),
                focus: self.border.focus.lerp(target.border.focus, t),
                active: self.border.active.lerp(target.border.active, t),
            },
            control: ControlTokens {
                background: self.control.background.lerp(target.control.background, t),
                hover: self.control.hover.lerp(target.control.hover, t),
                active: self.control.active.lerp(target.control.active, t),
                disabled: self.control.disabled.lerp(target.control.disabled, t),
                focus: self.control.focus.lerp(target.control.focus, t),
            },
            search: SearchBarTokens {
                background: self.search.background.lerp(target.search.background, t),
                border: self.search.border.lerp(target.search.border, t),
                text: self.search.text.lerp(target.search.text, t),
                placeholder: self.search.placeholder.lerp(target.search.placeholder, t),
                icon: self.search.icon.lerp(target.search.icon, t),
                focus: self.search.focus.lerp(target.search.focus, t),
                selection: self.search.selection.lerp(target.search.selection, t),
            },
            result: ResultTokens {
                background: self.result.background.lerp(target.result.background, t),
                hover: self.result.hover.lerp(target.result.hover, t),
                selected: self.result.selected.lerp(target.result.selected, t),
                title: self.result.title.lerp(target.result.title, t),
                description: self.result.description.lerp(target.result.description, t),
                icon_background: self
                    .result
                    .icon_background
                    .lerp(target.result.icon_background, t),
            },
            effect: EffectTokens {
                shadow: self.effect.shadow.lerp(target.effect.shadow, t),
                blur: f_mix(self.effect.blur, target.effect.blur),
                glow: self.effect.glow.lerp(target.effect.glow, t),
                opacity: f_mix(self.effect.opacity, target.effect.opacity),
                corner_radius: f_mix(self.effect.corner_radius, target.effect.corner_radius),
                capsule_radius: f_mix(self.effect.capsule_radius, target.effect.capsule_radius),
            },
            motion: target.motion.clone(),
            status: target.status.clone(),
        }
    }

    pub fn preview_swatches(&self) -> [RgbaColor; 5] {
        [
            self.background.primary,
            self.surface.elevated,
            self.accent.primary,
            self.accent.secondary,
            self.text.primary,
        ]
    }
}
