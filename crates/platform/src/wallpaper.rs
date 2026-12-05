use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperDescriptor {
    pub path: Option<PathBuf>,
    pub source_key: String,
    pub monitor_label: String,
    pub status_detail: String,
    pub auto_detection_available: bool,
}

impl WallpaperDescriptor {
    pub fn unavailable(reason: impl Into<String>, auto_supported: bool) -> Self {
        Self {
            path: None,
            source_key: String::new(),
            monitor_label: "Primary".to_string(),
            status_detail: reason.into(),
            auto_detection_available: auto_supported,
        }
    }
}

pub fn build_wallpaper_source_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().into_owned();
    if let Ok(meta) = std::fs::metadata(path) {
        key.push('|');
        key.push_str(&meta.len().to_string());
        if let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(UNIX_EPOCH)
        {
            key.push('|');
            key.push_str(&dur.as_nanos().to_string());
        }
    }
    key
}

pub fn query_current_wallpaper(
    prefer_dark: bool,
    selected_monitor: Option<usize>,
) -> WallpaperDescriptor {
    #[cfg(windows)]
    {
        let _ = prefer_dark;
        crate::windows_impl::query_desktop_wallpaper(selected_monitor)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::query_desktop_wallpaper(prefer_dark, selected_monitor)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (prefer_dark, selected_monitor);
        WallpaperDescriptor::unavailable(
            "Automatic desktop wallpaper detection is unsupported on this OS. Select a manual image instead.",
            false,
        )
    }
}

pub fn available_wallpaper_monitors() -> Vec<String> {
    #[cfg(windows)]
    {
        crate::windows_impl::available_wallpaper_monitors()
    }
    #[cfg(not(windows))]
    {
        vec!["Primary Display".to_string()]
    }
}

pub struct WallpaperWatcherHandle {
    #[cfg(windows)]
    _inner: crate::windows_impl::WinWallpaperWatcher,
    #[cfg(target_os = "linux")]
    _inner: crate::linux::LinuxWallpaperWatcher,
}

pub fn start_wallpaper_watcher(
    tx: Sender<WallpaperDescriptor>,
    prefer_dark: bool,
    selected_monitor: Option<usize>,
) -> Option<WallpaperWatcherHandle> {
    #[cfg(windows)]
    {
        let _ = prefer_dark;
        crate::windows_impl::start_wallpaper_watcher(tx, selected_monitor)
            .map(|inner| WallpaperWatcherHandle { _inner: inner })
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::start_wallpaper_watcher(tx, prefer_dark, selected_monitor)
            .map(|inner| WallpaperWatcherHandle { _inner: inner })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (tx, prefer_dark, selected_monitor);
        None
    }
}

pub fn pick_wallpaper_image_file() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        crate::windows_impl::pick_image_file()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::pick_image_file()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

pub fn pick_directory_path(title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        crate::windows_impl::pick_folder(title)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::pick_folder(title)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = title;
        None
    }
}
