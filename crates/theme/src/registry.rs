use crate::builtins::{all_builtin_themes, builtin_theme};
use crate::definition::{BuiltinThemeId, ThemeDefinition};
use crate::io::{load_custom_themes_from_dir, save_custom_theme_to_dir};
use crate::tokens::ThemeError;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ThemeRegistry {
    builtins: Vec<ThemeDefinition>,
    custom: Vec<ThemeDefinition>,
    custom_dir: Option<PathBuf>,
}

impl Default for ThemeRegistry {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ThemeRegistry {
    pub fn new(custom_dir: Option<PathBuf>) -> Self {
        let builtins = all_builtin_themes();
        let custom = custom_dir
            .as_deref()
            .map(load_custom_themes_from_dir)
            .unwrap_or_default();
        Self {
            builtins,
            custom,
            custom_dir,
        }
    }

    pub fn reload_custom(&mut self) {
        self.custom = self
            .custom_dir
            .as_deref()
            .map(load_custom_themes_from_dir)
            .unwrap_or_default();
    }

    pub fn japanese_themes(&self) -> Vec<&ThemeDefinition> {
        self.builtins
            .iter()
            .filter(|t| t.id != BuiltinThemeId::AqiroClassic.id())
            .collect()
    }

    pub fn all_themes(&self) -> Vec<&ThemeDefinition> {
        self.builtins.iter().chain(self.custom.iter()).collect()
    }

    pub fn custom_themes(&self) -> &[ThemeDefinition] {
        &self.custom
    }

    pub fn get(&self, id: &str) -> &ThemeDefinition {
        if let Some(found) = self.builtins.iter().find(|t| t.id == id) {
            return found;
        }
        if let Some(found) = self.custom.iter().find(|t| t.id == id) {
            return found;
        }
        self.builtins
            .iter()
            .find(|t| t.id == BuiltinThemeId::AqiroClassic.id())
            .unwrap_or(&self.builtins[0])
    }

    pub fn default_classic(&self) -> ThemeDefinition {
        builtin_theme(BuiltinThemeId::AqiroClassic)
    }

    pub fn register_custom(&mut self, def: ThemeDefinition) -> Result<PathBuf, ThemeError> {
        let dir = self
            .custom_dir
            .as_deref()
            .unwrap_or_else(|| Path::new("themes"));
        let saved = save_custom_theme_to_dir(dir, &def)?;
        self.reload_custom();
        Ok(saved)
    }
}
