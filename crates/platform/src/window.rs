use aqiro_core::AppearanceConfig;
use raw_window_handle::RawWindowHandle;

pub fn apply_native_window_effects(
    handle: RawWindowHandle,
    appearance: &AppearanceConfig,
    is_dark: bool,
) {
    #[cfg(windows)]
    {
        crate::windows_impl::apply_native_window_effects(handle, appearance, is_dark);
    }
    #[cfg(not(windows))]
    {
        let _ = (handle, appearance, is_dark);
    }
}
