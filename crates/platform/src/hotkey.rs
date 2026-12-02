use crate::error::{PlatformError, Result};
use global_hotkey::GlobalHotKeyManager;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::sync::mpsc::Receiver;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    Registered(String),
    WaylandPortal(String),
    UnavailableWayland(String),
    Failed(String),
}

pub struct HotkeyHandle {
    manager: Option<GlobalHotKeyManager>,
    hotkey: Option<HotKey>,
    portal_rx: Option<Receiver<()>>,
    pub status: HotkeyStatus,
}

impl HotkeyHandle {
    pub fn empty() -> Self {
        Self {
            manager: None,
            hotkey: None,
            portal_rx: None,
            status: HotkeyStatus::Failed("no hotkey registered".to_string()),
        }
    }

    pub fn hotkey_id(&self) -> Option<u32> {
        self.hotkey.map(|hk| hk.id())
    }

    pub fn try_recv_portal_toggle(&self) -> bool {
        let Some(rx) = &self.portal_rx else {
            return false;
        };
        let mut triggered = false;
        while rx.try_recv().is_ok() {
            triggered = true;
        }
        triggered
    }
}

impl Drop for HotkeyHandle {
    fn drop(&mut self) {
        if let (Some(manager), Some(hotkey)) = (&self.manager, self.hotkey)
            && let Err(err) = manager.unregister(hotkey)
        {
            tracing::debug!(?err, "failed to unregister global hotkey on drop");
        }
    }
}

pub fn parse_hotkey_string(spec: &str) -> Result<HotKey> {
    let mut modifiers = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "alt" | "option" => modifiers |= Modifiers::ALT,
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "super" | "meta" | "win" | "cmd" => modifiers |= Modifiers::META,
            key => {
                if key_code.is_some() {
                    return Err(PlatformError::InvalidHotkey(format!(
                        "multiple primary keys in hotkey '{spec}'"
                    )));
                }
                key_code = Some(parse_key_code(key).ok_or_else(|| {
                    PlatformError::InvalidHotkey(format!("unsupported key '{key}' in '{spec}'"))
                })?);
            }
        }
    }

    let code = key_code.ok_or_else(|| {
        PlatformError::InvalidHotkey(format!("missing primary key in hotkey '{spec}'"))
    })?;
    let mods = (!modifiers.is_empty()).then_some(modifiers);
    Ok(HotKey::new(mods, code))
}

fn parse_key_code(key: &str) -> Option<Code> {
    match key {
        "space" => Some(Code::Space),
        "enter" | "return" => Some(Code::Enter),
        "tab" => Some(Code::Tab),
        "escape" | "esc" => Some(Code::Escape),
        "backspace" => Some(Code::Backspace),
        "left" | "arrowleft" => Some(Code::ArrowLeft),
        "right" | "arrowright" => Some(Code::ArrowRight),
        "up" | "arrowup" => Some(Code::ArrowUp),
        "down" | "arrowdown" => Some(Code::ArrowDown),
        "a" => Some(Code::KeyA),
        "b" => Some(Code::KeyB),
        "c" => Some(Code::KeyC),
        "d" => Some(Code::KeyD),
        "e" => Some(Code::KeyE),
        "f" => Some(Code::KeyF),
        "g" => Some(Code::KeyG),
        "h" => Some(Code::KeyH),
        "i" => Some(Code::KeyI),
        "j" => Some(Code::KeyJ),
        "k" => Some(Code::KeyK),
        "l" => Some(Code::KeyL),
        "m" => Some(Code::KeyM),
        "n" => Some(Code::KeyN),
        "o" => Some(Code::KeyO),
        "p" => Some(Code::KeyP),
        "q" => Some(Code::KeyQ),
        "r" => Some(Code::KeyR),
        "s" => Some(Code::KeyS),
        "t" => Some(Code::KeyT),
        "u" => Some(Code::KeyU),
        "v" => Some(Code::KeyV),
        "w" => Some(Code::KeyW),
        "x" => Some(Code::KeyX),
        "y" => Some(Code::KeyY),
        "z" => Some(Code::KeyZ),
        "f1" => Some(Code::F1),
        "f2" => Some(Code::F2),
        "f3" => Some(Code::F3),
        "f4" => Some(Code::F4),
        "f5" => Some(Code::F5),
        "f6" => Some(Code::F6),
        "f7" => Some(Code::F7),
        "f8" => Some(Code::F8),
        "f9" => Some(Code::F9),
        "f10" => Some(Code::F10),
        "f11" => Some(Code::F11),
        "f12" => Some(Code::F12),
        _ => None,
    }
}

pub fn register_global_hotkey(spec: &str) -> HotkeyHandle {
    #[cfg(target_os = "linux")]
    {
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        if session == "wayland" || wayland {
            let (tx, rx) = std::sync::mpsc::channel();
            match crate::wayland_portal::start_wayland_portal_hotkey(spec.to_string(), tx) {
                crate::wayland_portal::PortalBindResult::Bound => {
                    return HotkeyHandle {
                        manager: None,
                        hotkey: None,
                        portal_rx: Some(rx),
                        status: HotkeyStatus::WaylandPortal(spec.to_string()),
                    };
                }
                crate::wayland_portal::PortalBindResult::Unavailable(reason) => {
                    if std::env::var_os("DISPLAY").is_none() {
                        return HotkeyHandle {
                            manager: None,
                            hotkey: None,
                            portal_rx: None,
                            status: HotkeyStatus::UnavailableWayland(format!(
                                "{reason}; bind `aqiro --toggle` or click Install GNOME Shortcut in Settings"
                            )),
                        };
                    }
                }
            }
        }
    }

    let hotkey = match parse_hotkey_string(spec) {
        Ok(hk) => hk,
        Err(err) => {
            return HotkeyHandle {
                manager: None,
                hotkey: None,
                portal_rx: None,
                status: HotkeyStatus::Failed(err.to_string()),
            };
        }
    };

    match GlobalHotKeyManager::new() {
        Ok(manager) => match manager.register(hotkey) {
            Ok(()) => {
                #[cfg(target_os = "linux")]
                let status = {
                    let is_wayland = std::env::var("XDG_SESSION_TYPE")
                        .map(|s| s == "wayland")
                        .unwrap_or(false)
                        || std::env::var_os("WAYLAND_DISPLAY").is_some();
                    if is_wayland {
                        HotkeyStatus::UnavailableWayland(format!(
                            "Registered '{spec}' via XWayland; native Wayland windows may require portal or `aqiro --toggle`"
                        ))
                    } else {
                        HotkeyStatus::Registered(spec.to_string())
                    }
                };
                #[cfg(not(target_os = "linux"))]
                let status = HotkeyStatus::Registered(spec.to_string());

                HotkeyHandle {
                    manager: Some(manager),
                    hotkey: Some(hotkey),
                    portal_rx: None,
                    status,
                }
            }
            Err(err) => {
                tracing::warn!(%spec, %err, "failed to register global hotkey");
                HotkeyHandle {
                    manager: Some(manager),
                    hotkey: None,
                    portal_rx: None,
                    status: HotkeyStatus::Failed(format!("failed to register '{spec}': {err}")),
                }
            }
        },
        Err(err) => {
            tracing::warn!(%spec, %err, "hotkey manager init failed");
            HotkeyHandle {
                manager: None,
                hotkey: None,
                portal_rx: None,
                status: HotkeyStatus::Failed(format!("hotkey manager init failed: {err}")),
            }
        }
    }
}

pub fn normalize_shortcut_spec(spec: &str) -> Result<String> {
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut has_super = false;
    let mut primary: Option<String> = None;

    for raw in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => has_ctrl = true,
            "alt" | "option" => has_alt = true,
            "shift" => has_shift = true,
            "super" | "meta" | "win" | "cmd" => has_super = true,
            key => {
                if primary.is_some() {
                    return Err(PlatformError::InvalidHotkey(format!(
                        "multiple primary keys in '{spec}'"
                    )));
                }
                let _ = parse_key_code(key).ok_or_else(|| {
                    PlatformError::InvalidHotkey(format!("unsupported key '{key}' in '{spec}'"))
                })?;
                primary = Some(canonical_key_label(key));
            }
        }
    }

    let key = primary
        .ok_or_else(|| PlatformError::InvalidHotkey(format!("missing primary key in '{spec}'")))?;
    let mut parts = Vec::new();
    if has_ctrl {
        parts.push("Ctrl".to_string());
    }
    if has_alt {
        parts.push("Alt".to_string());
    }
    if has_shift {
        parts.push("Shift".to_string());
    }
    if has_super {
        parts.push("Super".to_string());
    }
    if parts.is_empty() {
        return Err(PlatformError::InvalidHotkey(format!(
            "shortcut '{spec}' must include at least one modifier (Alt, Ctrl, Shift, or Super)"
        )));
    }
    parts.push(key);
    Ok(parts.join("+"))
}

pub fn shortcuts_conflict(a: &str, b: &str) -> bool {
    match (normalize_shortcut_spec(a), normalize_shortcut_spec(b)) {
        (Ok(na), Ok(nb)) => na.eq_ignore_ascii_case(&nb),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

fn canonical_key_label(lower_or_raw: &str) -> String {
    match lower_or_raw.to_ascii_lowercase().as_str() {
        "space" => "Space".to_string(),
        "enter" | "return" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "backspace" => "Backspace".to_string(),
        "left" | "arrowleft" => "Left".to_string(),
        "right" | "arrowright" => "Right".to_string(),
        "up" | "arrowup" => "Up".to_string(),
        "down" | "arrowdown" => "Down".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_alt_space() {
        let hk = parse_hotkey_string("Alt+Space").expect("valid hotkey");
        assert_ne!(hk.id(), 0);
    }

    #[test]
    fn parses_mode_switch_arrow_shortcuts_and_detects_conflicts() {
        assert!(parse_hotkey_string("Alt+Right").is_ok());
        assert!(parse_hotkey_string("Alt+Left").is_ok());
        assert!(shortcuts_conflict("Alt+Left", "alt + left"));
        assert!(!shortcuts_conflict("Alt+Left", "Alt+Right"));
    }

    #[test]
    fn rejects_invalid_hotkey() {
        assert!(parse_hotkey_string("Alt+UnknownKey123").is_err());
        assert!(parse_hotkey_string("Alt").is_err());
    }
}
