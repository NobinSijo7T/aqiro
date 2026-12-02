use crate::contrast::ContrastValidator;
use crate::definition::{BuiltinThemeId, ThemeDefinition};
use crate::tokens::ThemeError;
use aqiro_core::THEME_STUDIO_SCHEMA_VERSION;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_IMPORT_BYTES: usize = 256 * 1024;
const EXPORT_KIND: &str = "aqiro-theme";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeExportBundle {
    pub schema_version: u32,
    pub kind: String,
    pub definition: ThemeDefinition,
}

pub fn export_theme_json(def: &ThemeDefinition) -> Result<String, ThemeError> {
    let mut sanitized = def.clone();
    sanitized.is_builtin = false;
    let bundle = ThemeExportBundle {
        schema_version: THEME_STUDIO_SCHEMA_VERSION,
        kind: EXPORT_KIND.to_string(),
        definition: sanitized,
    };
    Ok(serde_json::to_string_pretty(&bundle)?)
}

pub fn import_theme_json(raw: &str) -> Result<ThemeDefinition, ThemeError> {
    if raw.len() > MAX_IMPORT_BYTES {
        return Err(ThemeError::InvalidTheme(
            "theme file exceeds 256 KB maximum limit".to_string(),
        ));
    }

    let bundle: ThemeExportBundle = serde_json::from_str(raw)?;
    if bundle.kind != EXPORT_KIND {
        return Err(ThemeError::InvalidTheme(format!(
            "unsupported theme bundle kind '{}'",
            bundle.kind
        )));
    }
    if bundle.schema_version == 0 || bundle.schema_version > THEME_STUDIO_SCHEMA_VERSION {
        return Err(ThemeError::InvalidTheme(format!(
            "unsupported theme schema_version {}",
            bundle.schema_version
        )));
    }

    let mut def = bundle.definition;
    def.id = sanitize_custom_theme_id(&def.id)?;
    def.is_builtin = false;

    if def.name.trim().is_empty() || def.name.len() > 80 {
        return Err(ThemeError::InvalidTheme(
            "theme name must be 1..=80 characters".to_string(),
        ));
    }
    if def.description.len() > 240 || def.subtitle.len() > 120 {
        return Err(ThemeError::InvalidTheme(
            "theme description/subtitle exceeds safe length".to_string(),
        ));
    }
    if !def.supports_light && !def.supports_dark {
        return Err(ThemeError::InvalidTheme(
            "theme must support at least light or dark mode".to_string(),
        ));
    }
    if !def.effect_values_valid() {
        return Err(ThemeError::InvalidTheme(
            "invalid numeric effect or motion parameters".to_string(),
        ));
    }

    // Enforce accessibility on both variants when importing custom themes
    let dark_fb = def.dark.clone();
    ContrastValidator::validate_and_fix(&mut def.dark, &dark_fb);
    let light_fb = def.light.clone();
    ContrastValidator::validate_and_fix(&mut def.light, &light_fb);

    Ok(def)
}

trait EffectValidExt {
    fn effect_values_valid(&self) -> bool;
}

impl EffectValidExt for ThemeDefinition {
    fn effect_values_valid(&self) -> bool {
        let valid_tokens = |t: &crate::tokens::ThemeTokens| {
            t.effect.opacity.is_finite()
                && (0.3..=1.0).contains(&t.effect.opacity)
                && t.effect.corner_radius.is_finite()
                && (0.0..=32.0).contains(&t.effect.corner_radius)
                && t.motion.duration_fast.is_finite()
                && (0.0..=2.0).contains(&t.motion.duration_fast)
                && t.motion.duration_normal.is_finite()
                && (0.0..=2.0).contains(&t.motion.duration_normal)
                && t.motion.duration_slow.is_finite()
                && (0.0..=2.0).contains(&t.motion.duration_slow)
        };
        self.default_pattern_opacity.is_finite()
            && (0.0..=0.6).contains(&self.default_pattern_opacity)
            && valid_tokens(&self.dark)
            && valid_tokens(&self.light)
    }
}

fn sanitize_custom_theme_id(raw: &str) -> Result<String, ThemeError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.len() < 2 || trimmed.len() > 48 {
        return Err(ThemeError::InvalidTheme(
            "theme id must be 2..=48 characters".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err(ThemeError::InvalidTheme(
            "theme id may only contain a-z, 0-9, '_', and '-' (no paths)".to_string(),
        ));
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(ThemeError::InvalidTheme(
            "path separators are not permitted in theme id".to_string(),
        ));
    }
    // Keep custom themes separate from built-in themes
    if BuiltinThemeId::parse(&trimmed).is_some() {
        Ok(format!("custom_{trimmed}"))
    } else {
        Ok(trimmed)
    }
}

pub fn load_custom_themes_from_dir(dir: &Path) -> Vec<ThemeDefinition> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_IMPORT_BYTES as u64 {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            match import_theme_json(&raw) {
                Ok(def) => out.push(def),
                Err(err) => {
                    tracing::warn!(?err, file = %path.display(), "ignoring invalid custom theme file");
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn save_custom_theme_to_dir(dir: &Path, def: &ThemeDefinition) -> Result<PathBuf, ThemeError> {
    let safe_id = sanitize_custom_theme_id(&def.id)?;
    let mut clone = def.clone();
    clone.id = safe_id.clone();
    clone.is_builtin = false;
    let body = export_theme_json(&clone)?;
    std::fs::create_dir_all(dir).map_err(|e| ThemeError::WallpaperIo(e.to_string()))?;
    let path = dir.join(format!("{safe_id}.json"));
    std::fs::write(&path, body).map_err(|e| ThemeError::WallpaperIo(e.to_string()))?;
    Ok(path)
}
