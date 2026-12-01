use crate::error::Result;
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDensity {
    Compact,
    Expanded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: ThemeMode,
    pub accent_color: String,
    pub opacity: f32,
    pub blur_intensity: f32,
    pub border_radius: f32,
    pub font_size: f32,
    pub icon_size: f32,
    pub enable_windows_backdrop: bool,
    pub show_animations: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Light,
            accent_color: "#1E1E1E".to_string(),
            opacity: 1.0,
            blur_intensity: 0.0,
            border_radius: 0.0,
            font_size: 14.0,
            icon_size: 24.0,
            enable_windows_backdrop: false,
            show_animations: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutConfig {
    pub density: LayoutDensity,
    pub window_width: f32,
    pub window_height: f32,
    pub row_height: f32,
    pub show_preview_pane: bool,
    pub show_category_tabs: bool,
    pub remembered_x: Option<f32>,
    pub remembered_y: Option<f32>,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            density: LayoutDensity::Expanded,
            window_width: 860.0,
            window_height: 560.0,
            row_height: 54.0,
            show_preview_pane: true,
            show_category_tabs: true,
            remembered_x: None,
            remembered_y: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub toggle_launcher: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_launcher: "Alt+Space".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviorConfig {
    pub max_results: usize,
    pub search_debounce_ms: u64,
    pub hide_on_escape: bool,
    pub hide_on_launch: bool,
    pub track_usage_history: bool,
    pub start_on_login: bool,
}

impl Default for BehaviorConfig {
    fn default() -> Self {
        Self {
            max_results: 40,
            search_debounce_ms: 25,
            hide_on_escape: true,
            hide_on_launch: true,
            track_usage_history: true,
            start_on_login: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    pub indexed_directories: Vec<PathBuf>,
    pub excluded_directories: Vec<String>,
    pub max_index_depth: usize,
    pub max_indexed_files: usize,
    pub enable_app_provider: bool,
    pub enable_file_provider: bool,
    pub app_priority: i32,
    pub file_priority: i32,
    pub app_aliases: BTreeMap<String, String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        let mut indexed = Vec::new();
        if let Some(user_dirs) = UserDirs::new() {
            for dir in [
                user_dirs.desktop_dir(),
                user_dirs.document_dir(),
                user_dirs.download_dir(),
            ]
            .into_iter()
            .flatten()
            {
                if dir.exists() {
                    indexed.push(dir.to_path_buf());
                }
            }
            if indexed.is_empty() {
                indexed.push(user_dirs.home_dir().to_path_buf());
            }
        }

        let mut aliases = BTreeMap::new();
        aliases.insert("code".to_string(), "Visual Studio Code".to_string());
        aliases.insert("vscode".to_string(), "Visual Studio Code".to_string());
        aliases.insert("term".to_string(), "Terminal".to_string());

        Self {
            indexed_directories: indexed,
            excluded_directories: vec![
                ".git".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                ".cache".to_string(),
                "__pycache__".to_string(),
                ".venv".to_string(),
                "Windows".to_string(),
                "AppData".to_string(),
            ],
            max_index_depth: 6,
            max_indexed_files: 120_000,
            enable_app_provider: true,
            enable_file_provider: true,
            app_priority: 100,
            file_priority: 60,
            app_aliases: aliases,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct AppConfig {
    pub profile_name: String,
    pub appearance: AppearanceConfig,
    pub layout: LayoutConfig,
    pub hotkeys: HotkeyConfig,
    pub behavior: BehaviorConfig,
    pub search: SearchConfig,
}

impl AppConfig {
    pub fn data_dir() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("io", "aqiro", "AQIRO") {
            proj.data_local_dir().to_path_buf()
        } else {
            PathBuf::from(".aqiro")
        }
    }

    pub fn config_path() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("io", "aqiro", "AQIRO") {
            proj.config_dir().join("config.toml")
        } else {
            PathBuf::from("aqiro.toml")
        }
    }

    pub fn db_path() -> PathBuf {
        Self::data_dir().join("state.db")
    }

    pub fn load_or_default() -> Self {
        let path = Self::config_path();
        if !path.exists() {
            let cfg = Self {
                profile_name: "Default".to_string(),
                ..Self::default()
            };
            if let Err(err) = cfg.save_to(&path) {
                tracing::warn!(?err, "failed to write initial default config");
            }
            return cfg;
        }

        match std::fs::read_to_string(&path) {
            Ok(raw) => match toml::from_str::<Self>(&raw) {
                Ok(mut cfg) => {
                    if cfg.profile_name.is_empty() {
                        cfg.profile_name = "Default".to_string();
                    }
                    cfg
                }
                Err(err) => {
                    tracing::warn!(?err, "invalid config.toml; falling back to defaults");
                    Self::default()
                }
            },
            Err(err) => {
                tracing::warn!(?err, "failed to read config.toml; falling back to defaults");
                Self::default()
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)?;
        std::fs::write(path, body)?;
        Ok(())
    }

    pub fn parse_accent_rgb(&self) -> [u8; 3] {
        let hex = self.appearance.accent_color.trim().trim_start_matches('#');
        if hex.len() == 6
            && let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
            )
        {
            return [r, g, b];
        }
        [79, 140, 255]
    }
}
