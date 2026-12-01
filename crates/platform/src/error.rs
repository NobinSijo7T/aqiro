use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("action failed: {0}")]
    ActionFailed(String),

    #[error("hotkey parse error: {0}")]
    InvalidHotkey(String),

    #[error("hotkey registration failed: {0}")]
    HotkeyRegistration(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;
