pub mod actions;
pub mod app_discovery;
pub mod clipboard;
pub mod error;
pub mod hotkey;
pub mod ipc;
pub mod resources;
pub mod secrets;
pub mod startup;
pub mod wallpaper;
pub mod window;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod wayland_portal;
#[cfg(windows)]
mod windows_impl;

pub use actions::{ActionOutcome, execute_action};
pub use app_discovery::{DiscoveredApp, discover_applications};
pub use clipboard::{ClipboardEvent, ClipboardServiceHandle};
pub use error::{PlatformError, Result};
pub use hotkey::{
    HotkeyHandle, HotkeyStatus, normalize_shortcut_spec, parse_hotkey_string,
    register_global_hotkey, shortcuts_conflict,
};
pub use ipc::{
    InstanceLock, IpcCommand, IpcListener, acquire_single_instance_lock, send_ipc_command,
};
pub use resources::SystemResourceState;
pub use secrets::{MemorySecretStore, OsSecretStore, SecretId, SecretStore, mask_secret_preview};
pub use startup::{
    StartupRegistrationState, prefers_reduced_motion, query_launch_at_login, set_launch_at_login,
    sync_launch_at_login_if_enabled,
};
pub use wallpaper::{
    WallpaperDescriptor, WallpaperWatcherHandle, available_wallpaper_monitors,
    build_wallpaper_source_key, pick_directory_path, pick_wallpaper_image_file,
    query_current_wallpaper, start_wallpaper_watcher,
};
pub use window::apply_native_window_effects;

pub fn set_app_user_model_id(app_id: &str) {
    #[cfg(windows)]
    crate::windows_impl::set_app_user_model_id(app_id);
    #[cfg(not(windows))]
    let _ = app_id;
}

pub fn show_fatal_error_dialog(title: &str, message: &str) {
    #[cfg(windows)]
    crate::windows_impl::show_fatal_error_dialog(title, message);
    #[cfg(not(windows))]
    {
        let _ = (title, message);
    }
}

pub fn extract_shell_icon_rgba(path: &std::path::Path) -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(windows)]
    {
        crate::windows_impl::extract_icon_rgba(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

pub fn trim_process_memory() {
    #[cfg(windows)]
    {
        crate::windows_impl::trim_process_memory();
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}

pub fn install_desktop_shortcut_binding(spec: &str) -> Result<String> {
    #[cfg(target_os = "linux")]
    {
        linux::install_gnome_shortcut_binding(spec)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = spec;
        Ok("Native global hotkey is managed directly on this platform".to_string())
    }
}
