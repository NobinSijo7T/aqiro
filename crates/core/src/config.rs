use crate::error::Result;
use crate::intelli::IntelliSearchConfig;
use crate::modes::{AiConfig, DEFAULT_GROQ_MODEL, SearchMode, WebSearchModeConfig};
use crate::theme_config::{AdaptiveThemeConfig, PatternConfig, THEME_STUDIO_SCHEMA_VERSION};
#[cfg(windows)]
use directories::BaseDirs;
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Dark,
    Light,
    #[serde(alias = "follow_windows", alias = "follow_system")]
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
    pub schema_version: u32,
    pub active_theme_id: String,
    pub previous_theme_id: Option<String>,
    pub theme: ThemeMode,
    pub accent_color: String,
    pub opacity: f32,
    pub blur_intensity: f32,
    pub border_radius: f32,
    pub font_size: f32,
    pub icon_size: f32,
    pub wallpaper_tint_strength: f32,
    pub enable_windows_backdrop: bool,
    pub show_animations: bool,
    pub background_image_path: Option<PathBuf>,
    pub background_image_opacity: f32,
    pub pattern: PatternConfig,
    pub adaptive: AdaptiveThemeConfig,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            schema_version: THEME_STUDIO_SCHEMA_VERSION,
            active_theme_id: "aqiro_classic".to_string(),
            previous_theme_id: None,
            theme: ThemeMode::Light,
            accent_color: "#1E1E1E".to_string(),
            opacity: 1.0,
            blur_intensity: 0.0,
            border_radius: 0.0,
            font_size: 14.0,
            icon_size: 24.0,
            wallpaper_tint_strength: 0.16,
            enable_windows_backdrop: false,
            show_animations: true,
            background_image_path: None,
            background_image_opacity: 0.28,
            pattern: PatternConfig::default(),
            adaptive: AdaptiveThemeConfig::default(),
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
    pub toggle_intelli: String,
    pub next_mode: String,
    pub prev_mode: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_launcher: "Alt+Space".to_string(),
            toggle_intelli: "Ctrl+Shift+I".to_string(),
            next_mode: "Alt+Right".to_string(),
            prev_mode: "Alt+Left".to_string(),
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
    pub excluded_paths: Vec<PathBuf>,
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
            excluded_paths: Vec::new(),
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
pub struct OnboardingConfig {
    pub onboarding_completed: bool,
    pub onboarding_version: u32,
    pub last_completed_step: u8,
    pub reduced_motion_override: Option<bool>,
}

impl Default for OnboardingConfig {
    fn default() -> Self {
        Self {
            onboarding_completed: false,
            onboarding_version: 1,
            last_completed_step: 0,
            reduced_motion_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    pub enabled: bool,
    pub capture_images: bool,
    pub max_history_items: usize,
    pub auto_paste_on_select: bool,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            capture_images: true,
            max_history_items: 100,
            auto_paste_on_select: true,
        }
    }
}

pub const UPDATE_CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Beta => "Beta",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCheckInterval {
    #[default]
    Daily,
    Weekly,
}

impl UpdateCheckInterval {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
        }
    }

    pub fn interval_seconds(self) -> i64 {
        match self {
            Self::Daily => 86_400,
            Self::Weekly => 604_800,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub schema_version: u32,
    pub automatic_update_checks: bool,
    pub automatic_downloads: bool,
    pub automatic_installation: bool,
    pub update_channel: UpdateChannel,
    pub update_check_interval: UpdateCheckInterval,
    pub last_update_check: Option<i64>,
    pub last_successful_update_check: Option<i64>,
    pub dismissed_update_version: Option<String>,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            schema_version: UPDATE_CONFIG_SCHEMA_VERSION,
            automatic_update_checks: true,
            automatic_downloads: false,
            automatic_installation: false,
            update_channel: UpdateChannel::Stable,
            update_check_interval: UpdateCheckInterval::Daily,
            last_update_check: None,
            last_successful_update_check: None,
            dismissed_update_version: None,
        }
    }
}

impl UpdateConfig {
    /// Automatic installer downloads apply only on Windows; Linux always updates manually.
    pub fn effective_automatic_downloads(&self) -> bool {
        cfg!(windows) && self.automatic_downloads
    }

    /// Automatic silent installation is never enabled on Linux and defaults off on Windows.
    pub fn effective_automatic_installation(&self) -> bool {
        cfg!(windows) && self.automatic_installation
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct AppConfig {
    pub profile_name: String,
    pub default_search_mode: SearchMode,
    pub appearance: AppearanceConfig,
    pub layout: LayoutConfig,
    pub hotkeys: HotkeyConfig,
    pub behavior: BehaviorConfig,
    pub search: SearchConfig,
    pub web_search: WebSearchModeConfig,
    pub ai: AiConfig,
    pub clipboard: ClipboardConfig,
    pub intelli: IntelliSearchConfig,
    pub onboarding: OnboardingConfig,
    pub updates: UpdateConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub root_dir: PathBuf,
    pub config_dir: PathBuf,
    pub database_dir: PathBuf,
    pub index_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        #[cfg(windows)]
        {
            let root_dir = BaseDirs::new()
                .map(|b| b.data_local_dir().join("AQIRO"))
                .or_else(|| {
                    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AQIRO"))
                })
                .unwrap_or_else(|| std::env::temp_dir().join("AQIRO"));
            Self::from_windows_root(root_dir)
        }
        #[cfg(not(windows))]
        {
            if let Some(proj) = ProjectDirs::from("io", "aqiro", "AQIRO") {
                let data_dir = proj.data_local_dir().to_path_buf();
                Self {
                    root_dir: data_dir.clone(),
                    config_dir: proj.config_dir().to_path_buf(),
                    database_dir: data_dir.clone(),
                    index_dir: data_dir.join("tantivy_index"),
                    cache_dir: proj.cache_dir().to_path_buf(),
                    logs_dir: data_dir.join("logs"),
                }
            } else {
                let root_dir = PathBuf::from(".aqiro");
                Self {
                    config_dir: root_dir.join("config"),
                    database_dir: root_dir.join("database"),
                    index_dir: root_dir.join("index"),
                    cache_dir: root_dir.join("cache"),
                    logs_dir: root_dir.join("logs"),
                    root_dir,
                }
            }
        }
    }

    pub fn from_windows_root(root_dir: PathBuf) -> Self {
        Self {
            config_dir: root_dir.join("config"),
            database_dir: root_dir.join("database"),
            index_dir: root_dir.join("index"),
            cache_dir: root_dir.join("cache"),
            logs_dir: root_dir.join("logs"),
            root_dir,
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn db_path(&self) -> PathBuf {
        self.database_dir.join("state.db")
    }

    pub fn clipboard_db_path(&self) -> PathBuf {
        self.database_dir.join("clipboard.db")
    }

    pub fn clipboard_images_dir(&self) -> PathBuf {
        self.root_dir.join("clipboard_images")
    }

    pub fn intelli_db_path(&self) -> PathBuf {
        self.database_dir.join("intelli.db")
    }

    pub fn intelli_tantivy_dir(&self) -> PathBuf {
        self.root_dir.join("intelli_tantivy")
    }

    pub fn update_cache_path(&self) -> PathBuf {
        self.cache_dir.join("update_cache.json")
    }

    pub fn ensure_all(&self) -> Result<()> {
        for dir in [
            &self.config_dir,
            &self.database_dir,
            &self.index_dir,
            &self.cache_dir,
            &self.logs_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub migrated_config: Option<PathBuf>,
    pub migrated_database: Option<PathBuf>,
    pub migrated_index: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct LegacyLocations {
    pub config_candidates: Vec<PathBuf>,
    pub db_candidates: Vec<PathBuf>,
    pub index_candidates: Vec<PathBuf>,
}

impl AppConfig {
    pub fn paths() -> AppPaths {
        AppPaths::resolve()
    }

    pub fn data_dir() -> PathBuf {
        Self::paths().root_dir
    }

    pub fn config_dir() -> PathBuf {
        Self::paths().config_dir
    }

    pub fn config_path() -> PathBuf {
        Self::paths().config_path()
    }

    pub fn database_dir() -> PathBuf {
        Self::paths().database_dir
    }

    pub fn db_path() -> PathBuf {
        Self::paths().db_path()
    }

    pub fn index_dir() -> PathBuf {
        Self::paths().index_dir
    }

    pub fn cache_dir() -> PathBuf {
        Self::paths().cache_dir
    }

    pub fn logs_dir() -> PathBuf {
        Self::paths().logs_dir
    }

    pub fn custom_themes_dir() -> PathBuf {
        Self::config_dir().join("themes")
    }

    pub fn ensure_data_dirs() -> Result<()> {
        Self::paths().ensure_all()
    }

    pub fn migrate_legacy_data_if_needed() -> MigrationReport {
        let dest = Self::paths();
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut legacy = LegacyLocations::default();

        #[cfg(windows)]
        {
            // 1. Previous ProjectDirs::from("io", "aqiro", "AQIRO") Roaming & Local locations
            if let Some(proj) = ProjectDirs::from("io", "aqiro", "AQIRO") {
                legacy
                    .config_candidates
                    .push(proj.config_dir().join("config.toml"));
                legacy
                    .db_candidates
                    .push(proj.data_local_dir().join("state.db"));
                legacy
                    .index_candidates
                    .push(proj.data_local_dir().join("tantivy_index"));
            }

            // 2. Flat root layout if an earlier build placed files directly in %LOCALAPPDATA%\AQIRO
            legacy
                .config_candidates
                .push(dest.root_dir.join("config.toml"));
            legacy.db_candidates.push(dest.root_dir.join("state.db"));
            legacy
                .index_candidates
                .push(dest.root_dir.join("tantivy_index"));

            // 3. Portable / exe-adjacent files from standalone aqiro.exe runs
            if let Ok(exe_path) = std::env::current_exe()
                && let Some(exe_dir) = exe_path.parent()
            {
                legacy.config_candidates.push(exe_dir.join("aqiro.toml"));
                legacy
                    .config_candidates
                    .push(exe_dir.join(".aqiro").join("config.toml"));
                legacy
                    .db_candidates
                    .push(exe_dir.join(".aqiro").join("state.db"));
                legacy
                    .index_candidates
                    .push(exe_dir.join(".aqiro").join("tantivy_index"));
            }
        }

        migrate_legacy_data_to(&dest, &legacy)
    }

    pub fn load_or_default() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let backup_path = config_backup_path(path);
        if !path.exists() {
            if let Some(recovered) = Self::try_read_valid_config(&backup_path) {
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup_path.display(),
                    "config.toml missing; restored from backup"
                );
                let _ = recovered.write_atomic_to(path);
                return recovered;
            }
            let cfg = Self {
                profile_name: "Default".to_string(),
                ..Self::default()
            };
            if let Err(err) = cfg.save_to(path) {
                tracing::warn!(?err, "failed to write initial default config");
            }
            return cfg;
        }

        if let Some(mut cfg) = Self::try_read_valid_config(path) {
            if cfg.profile_name.is_empty() {
                cfg.profile_name = "Default".to_string();
            }
            if cfg
                .ai
                .groq
                .preferred_model
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case("allam-2-7b"))
            {
                cfg.ai.groq.preferred_model = Some(DEFAULT_GROQ_MODEL.to_string());
                let _ = cfg.save_to(path);
            }
            return cfg;
        }

        if let Some(recovered) = Self::try_read_valid_config(&backup_path) {
            tracing::warn!(
                path = %path.display(),
                backup = %backup_path.display(),
                "config.toml empty or corrupted; restored from backup"
            );
            let _ = recovered.write_atomic_to(path);
            return recovered;
        }

        tracing::warn!(
            path = %path.display(),
            "config.toml empty or unreadable and no valid backup exists; using defaults"
        );
        Self::default()
    }

    fn try_read_valid_config(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        if raw.trim().is_empty() {
            return None;
        }
        toml::from_str::<Self>(&raw).ok()
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if Self::try_read_valid_config(path).is_some() {
            let backup_path = config_backup_path(path);
            let _ = std::fs::copy(path, backup_path);
        }
        self.write_atomic_to(path)
    }

    fn write_atomic_to(&self, path: &Path) -> Result<()> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml");
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path =
            path.with_file_name(format!("{file_name}.tmp.{}.{nonce}", std::process::id()));
        {
            let mut f = std::fs::File::create(&tmp_path)?;
            f.write_all(body.as_bytes())?;
            f.sync_all()?;
        }
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err.into());
        }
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
        [30, 30, 30]
    }
}

fn config_backup_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    path.with_file_name(format!("{file_name}.bak"))
}

pub fn migrate_legacy_data_to(dest: &AppPaths, legacy: &LegacyLocations) -> MigrationReport {
    let mut report = MigrationReport::default();

    let dest_cfg = dest.config_path();
    if !is_non_empty_file(&dest_cfg) {
        for src in &legacy.config_candidates {
            if src != &dest_cfg && is_non_empty_file(src) {
                if copy_file_atomically(src, &dest_cfg).is_ok() {
                    report.migrated_config = Some(src.clone());
                }
                break;
            }
        }
    }

    let dest_db = dest.db_path();
    if !is_non_empty_file(&dest_db) {
        for src in &legacy.db_candidates {
            if src != &dest_db && is_non_empty_file(src) {
                if copy_file_atomically(src, &dest_db).is_ok() {
                    report.migrated_database = Some(src.clone());
                }
                break;
            }
        }
    }

    if !dest.index_dir.join("meta.json").exists() {
        for src in &legacy.index_candidates {
            if src != &dest.index_dir && src.join("meta.json").exists() {
                if copy_tantivy_dir(src, &dest.index_dir).is_ok() {
                    report.migrated_index = Some(src.clone());
                }
                break;
            }
        }
    }

    report
}

fn is_non_empty_file(path: &Path) -> bool {
    path.is_file()
        && std::fs::metadata(path)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
}

fn copy_file_atomically(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_extension("migrating.tmp");
    std::fs::copy(src, &tmp)?;
    std::fs::rename(&tmp, dst)?;
    Ok(())
}

fn copy_tantivy_dir(src_dir: &Path, dst_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst_dir)?;
    for entry in std::fs::read_dir(src_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        // Skip Tantivy lock files so stale locks are never carried over
        if name_str.ends_with(".lock") {
            continue;
        }
        let target = dst_dir.join(&name);
        if !target.exists() {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_config_persists_and_resumes() {
        let tmp = std::env::temp_dir().join(format!("aqiro-cfg-test-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&tmp);

        let mut cfg = AppConfig {
            profile_name: "Default".to_string(),
            ..AppConfig::default()
        };
        cfg.behavior.start_on_login = true;
        cfg.onboarding.last_completed_step = 2;
        cfg.onboarding.onboarding_completed = false;
        cfg.save_to(&tmp).expect("save config");

        let raw = std::fs::read_to_string(&tmp).expect("read config");
        let loaded: AppConfig = toml::from_str(&raw).expect("parse config");
        assert!(loaded.behavior.start_on_login);
        assert_eq!(loaded.onboarding.last_completed_step, 2);
        assert!(!loaded.onboarding.onboarding_completed);
        assert_eq!(loaded.onboarding.onboarding_version, 1);
        assert_eq!(loaded.updates.schema_version, UPDATE_CONFIG_SCHEMA_VERSION);
        assert!(loaded.updates.automatic_update_checks);
        assert!(!loaded.updates.automatic_downloads);
        assert!(!loaded.updates.automatic_installation);
        assert_eq!(loaded.updates.update_channel, UpdateChannel::Stable);
        assert_eq!(
            loaded.updates.update_check_interval,
            UpdateCheckInterval::Daily
        );

        cfg.updates.automatic_update_checks = false;
        cfg.updates.update_channel = UpdateChannel::Beta;
        cfg.updates.update_check_interval = UpdateCheckInterval::Weekly;
        cfg.updates.dismissed_update_version = Some("1.2.3".to_string());
        cfg.updates.last_update_check = Some(1_700_000_000);
        cfg.updates.last_successful_update_check = Some(1_700_000_005);
        cfg.save_to(&tmp).expect("save updated config");
        let reloaded: AppConfig =
            toml::from_str(&std::fs::read_to_string(&tmp).expect("re-read")).expect("parse");
        assert!(!reloaded.updates.automatic_update_checks);
        assert_eq!(reloaded.updates.update_channel, UpdateChannel::Beta);
        assert_eq!(
            reloaded.updates.update_check_interval,
            UpdateCheckInterval::Weekly
        );
        assert_eq!(
            reloaded.updates.dismissed_update_version.as_deref(),
            Some("1.2.3")
        );
        assert_eq!(reloaded.updates.last_update_check, Some(1_700_000_000));
        assert_eq!(
            reloaded.updates.last_successful_update_check,
            Some(1_700_000_005)
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn legacy_migration_is_idempotent_and_never_overwrites() {
        let base = std::env::temp_dir().join(format!("aqiro-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        let dest = AppPaths::from_windows_root(base.join("local_aqiro"));
        let legacy_root = base.join("legacy");
        let legacy_cfg = legacy_root.join("config.toml");
        let legacy_db = legacy_root.join("state.db");
        let legacy_idx = legacy_root.join("tantivy_index");

        std::fs::create_dir_all(&legacy_idx).expect("create legacy index");
        std::fs::write(&legacy_cfg, "profile_name = \"Migrated\"\n").expect("write legacy cfg");
        std::fs::write(&legacy_db, b"sqlite-placeholder").expect("write legacy db");
        std::fs::write(legacy_idx.join("meta.json"), b"{}").expect("write meta.json");
        std::fs::write(legacy_idx.join(".tantivy-writer.lock"), b"lock").expect("write lock");

        let legacy = LegacyLocations {
            config_candidates: vec![legacy_cfg.clone()],
            db_candidates: vec![legacy_db.clone()],
            index_candidates: vec![legacy_idx.clone()],
        };

        let first = migrate_legacy_data_to(&dest, &legacy);
        assert_eq!(first.migrated_config, Some(legacy_cfg.clone()));
        assert_eq!(first.migrated_database, Some(legacy_db.clone()));
        assert_eq!(first.migrated_index, Some(legacy_idx.clone()));
        assert!(dest.config_path().exists());
        assert!(dest.db_path().exists());
        assert!(dest.index_dir.join("meta.json").exists());
        assert!(!dest.index_dir.join(".tantivy-writer.lock").exists());

        // Modify destination config to verify second run never overwrites valid user data
        std::fs::write(dest.config_path(), "profile_name = \"UserEdited\"\n")
            .expect("edit dest cfg");
        let second = migrate_legacy_data_to(&dest, &legacy);
        assert!(second.migrated_config.is_none());
        assert!(second.migrated_database.is_none());
        assert!(second.migrated_index.is_none());
        assert_eq!(
            std::fs::read_to_string(dest.config_path()).expect("read dest cfg"),
            "profile_name = \"UserEdited\"\n"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn corrupted_or_empty_config_recovers_from_backup() {
        let base =
            std::env::temp_dir().join(format!("aqiro-config-backup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp config dir");

        let cfg_path = base.join("config.toml");
        let mut cfg = AppConfig::default();
        cfg.intelli.enabled = true;
        cfg.intelli
            .indexed_directories
            .push(base.join("indexed_docs"));
        cfg.save_to(&cfg_path).expect("initial save");
        cfg.save_to(&cfg_path)
            .expect("second save refreshes backup");

        // Simulate power-loss truncation leaving an empty config.toml on disk.
        std::fs::write(&cfg_path, "").expect("truncate config");
        let recovered = AppConfig::load_from(&cfg_path);
        assert!(recovered.intelli.enabled);
        assert_eq!(
            recovered.intelli.indexed_directories,
            vec![base.join("indexed_docs")]
        );

        // Simulate corrupted TOML bytes.
        std::fs::write(&cfg_path, "[broken toml").expect("corrupt config");
        let recovered = AppConfig::load_from(&cfg_path);
        assert_eq!(
            recovered.intelli.indexed_directories,
            vec![base.join("indexed_docs")]
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
