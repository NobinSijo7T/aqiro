use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const THEME_STUDIO_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternStyle {
    #[default]
    ThemeDefault,
    None,
    Seigaiha,
    Asanoha,
    InkWash,
    Bamboo,
    PaperGrain,
    RetroGrid,
    MochiCircles,
    Brushstroke,
}

impl PatternStyle {
    pub const SELECTABLE: [Self; 10] = [
        Self::ThemeDefault,
        Self::None,
        Self::Seigaiha,
        Self::Asanoha,
        Self::InkWash,
        Self::Bamboo,
        Self::PaperGrain,
        Self::RetroGrid,
        Self::MochiCircles,
        Self::Brushstroke,
    ];

    pub const CONCRETE: [Self; 8] = [
        Self::Seigaiha,
        Self::Asanoha,
        Self::InkWash,
        Self::Bamboo,
        Self::PaperGrain,
        Self::RetroGrid,
        Self::MochiCircles,
        Self::Brushstroke,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ThemeDefault => "theme_default",
            Self::None => "none",
            Self::Seigaiha => "seigaiha",
            Self::Asanoha => "asanoha",
            Self::InkWash => "ink_wash",
            Self::Bamboo => "bamboo",
            Self::PaperGrain => "paper_grain",
            Self::RetroGrid => "retro_grid",
            Self::MochiCircles => "mochi_circles",
            Self::Brushstroke => "brushstroke",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ThemeDefault => "Theme Default",
            Self::None => "None (Clean)",
            Self::Seigaiha => "Seigaiha Waves",
            Self::Asanoha => "Asanoha Star",
            Self::InkWash => "Ink Wash Mist",
            Self::Bamboo => "Bamboo Lines",
            Self::PaperGrain => "Rice Paper Grain",
            Self::RetroGrid => "Shōwa City Grid",
            Self::MochiCircles => "Mochi Dot & Petal",
            Self::Brushstroke => "Katana & Brush",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternPlacement {
    #[default]
    FullCanvas,
    HeaderAndMargins,
    SubtleCorner,
    BehindInput,
}

impl PatternPlacement {
    pub const ALL: [Self; 4] = [
        Self::FullCanvas,
        Self::HeaderAndMargins,
        Self::SubtleCorner,
        Self::BehindInput,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::FullCanvas => "Full Canvas",
            Self::HeaderAndMargins => "Header & Margins",
            Self::SubtleCorner => "Subtle Corner",
            Self::BehindInput => "Behind Search Bar",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternConfig {
    pub enabled: bool,
    pub style: PatternStyle,
    pub opacity: f32,
    pub scale: f32,
    pub intensity: f32,
    pub placement: PatternPlacement,
    pub animate: bool,
}

impl Default for PatternConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: PatternStyle::ThemeDefault,
            opacity: 0.12,
            scale: 1.0,
            intensity: 0.75,
            placement: PatternPlacement::FullCanvas,
            animate: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveMode {
    #[default]
    AutoAdapt,
    AdaptOnce,
    ManualWallpaper,
}

impl AdaptiveMode {
    pub const ALL: [Self; 3] = [Self::AutoAdapt, Self::AdaptOnce, Self::ManualWallpaper];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::AutoAdapt => "Auto Adapt",
            Self::AdaptOnce => "Adapt Once",
            Self::ManualWallpaper => "Manual Wallpaper",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveSource {
    #[default]
    DesktopWallpaper,
    ManualImage,
    Disabled,
}

impl AdaptiveSource {
    pub const ALL: [Self; 3] = [Self::DesktopWallpaper, Self::ManualImage, Self::Disabled];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::DesktopWallpaper => "Desktop Wallpaper",
            Self::ManualImage => "Manual Image",
            Self::Disabled => "Disable Adaptation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveIntensity {
    Subtle,
    #[default]
    Balanced,
    Expressive,
}

impl AdaptiveIntensity {
    pub const ALL: [Self; 3] = [Self::Subtle, Self::Balanced, Self::Expressive];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Subtle => "Subtle",
            Self::Balanced => "Balanced",
            Self::Expressive => "Expressive",
        }
    }

    pub fn blend_factor(self) -> f32 {
        match self {
            Self::Subtle => 0.24,
            Self::Balanced => 0.48,
            Self::Expressive => 0.74,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveUpdateBehavior {
    #[default]
    Immediate,
    OnOpen,
    ManualOnly,
}

impl AdaptiveUpdateBehavior {
    pub const ALL: [Self; 3] = [Self::Immediate, Self::OnOpen, Self::ManualOnly];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Immediate => "When wallpaper changes",
            Self::OnOpen => "When AQIRO opens",
            Self::ManualOnly => "Manual refresh only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveScope {
    UiColorsOnly,
    #[default]
    UiAndWallpaperTint,
    UiTintAndAccents,
}

impl AdaptiveScope {
    pub const ALL: [Self; 3] = [
        Self::UiColorsOnly,
        Self::UiAndWallpaperTint,
        Self::UiTintAndAccents,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::UiColorsOnly => "UI colours only",
            Self::UiAndWallpaperTint => "UI colours & wallpaper tint",
            Self::UiTintAndAccents => "UI colours, tint & decorative accents",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractedSwatch {
    pub hex: String,
    pub weight: f32,
    pub saturation: f32,
    pub luminance: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedAdaptiveSnapshot {
    pub source_key: String,
    pub source_label: String,
    pub extracted_swatches: Vec<ExtractedSwatch>,
    pub dominant_hex: String,
    pub secondary_hex: String,
    pub accent_hex: String,
    pub mean_brightness: f32,
    pub mean_saturation: f32,
    pub contrast_adjusted: bool,
    pub derived_preview_hexes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdaptiveThemeConfig {
    pub enabled: bool,
    pub source: AdaptiveSource,
    pub mode: AdaptiveMode,
    pub manual_wallpaper_path: Option<PathBuf>,
    pub intensity: AdaptiveIntensity,
    pub update_behavior: AdaptiveUpdateBehavior,
    pub scope: AdaptiveScope,
    pub selected_monitor_index: Option<usize>,
    pub cached_snapshot: Option<CachedAdaptiveSnapshot>,
}

impl Default for AdaptiveThemeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source: AdaptiveSource::DesktopWallpaper,
            mode: AdaptiveMode::AutoAdapt,
            manual_wallpaper_path: None,
            intensity: AdaptiveIntensity::Balanced,
            update_behavior: AdaptiveUpdateBehavior::Immediate,
            scope: AdaptiveScope::UiAndWallpaperTint,
            selected_monitor_index: None,
            cached_snapshot: None,
        }
    }
}
