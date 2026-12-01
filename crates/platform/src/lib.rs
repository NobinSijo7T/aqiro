pub mod actions;
pub mod app_discovery;
pub mod error;
pub mod hotkey;
pub mod ipc;
pub mod window;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod wayland_portal;
#[cfg(windows)]
mod windows_impl;

pub use actions::{ActionOutcome, execute_action};
pub use app_discovery::{DiscoveredApp, discover_applications};
pub use error::{PlatformError, Result};
pub use hotkey::{HotkeyHandle, HotkeyStatus, parse_hotkey_string, register_global_hotkey};
pub use ipc::{IpcCommand, IpcListener, send_ipc_command};
pub use window::apply_native_window_effects;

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
