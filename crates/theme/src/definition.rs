use crate::tokens::{RgbaColor, ThemeTokens};
use aqiro_core::PatternStyle;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinThemeId {
    KageProtocol,
    MatchaMist,
    MochiBloom,
    ShowaAfterglow,
    SumiNoKaze,
    AqiroClassic,
}

impl BuiltinThemeId {
    pub const JAPANESE: [Self; 5] = [
        Self::KageProtocol,
        Self::MatchaMist,
        Self::MochiBloom,
        Self::ShowaAfterglow,
        Self::SumiNoKaze,
    ];

    pub const ALL: [Self; 6] = [
        Self::KageProtocol,
        Self::MatchaMist,
        Self::MochiBloom,
        Self::ShowaAfterglow,
        Self::SumiNoKaze,
        Self::AqiroClassic,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::KageProtocol => "kage_protocol",
            Self::MatchaMist => "matcha_mist",
            Self::MochiBloom => "mochi_bloom",
            Self::ShowaAfterglow => "showa_afterglow",
            Self::SumiNoKaze => "sumi_no_kaze",
            Self::AqiroClassic => "aqiro_classic",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "kage_protocol" => Some(Self::KageProtocol),
            "matcha_mist" => Some(Self::MatchaMist),
            "mochi_bloom" => Some(Self::MochiBloom),
            "showa_afterglow" => Some(Self::ShowaAfterglow),
            "sumi_no_kaze" => Some(Self::SumiNoKaze),
            "aqiro_classic" => Some(Self::AqiroClassic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePolarity {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeDefinition {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub default_polarity: ThemePolarity,
    pub supports_light: bool,
    pub supports_dark: bool,
    pub default_pattern: PatternStyle,
    pub default_pattern_opacity: f32,
    pub adaptive_compatible: bool,
    pub is_builtin: bool,
    pub dark: ThemeTokens,
    pub light: ThemeTokens,
}

impl ThemeDefinition {
    pub fn resolve_variant(&self, is_dark: bool) -> &ThemeTokens {
        if is_dark { &self.dark } else { &self.light }
    }

    pub fn signature_tokens(&self) -> &ThemeTokens {
        match self.default_polarity {
            ThemePolarity::Dark => &self.dark,
            ThemePolarity::Light => &self.light,
        }
    }

    pub fn summary_swatches(&self) -> [RgbaColor; 5] {
        self.signature_tokens().preview_swatches()
    }
}
