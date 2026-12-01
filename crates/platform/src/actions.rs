use crate::error::Result;
use aqiro_core::ActionKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionOutcome {
    Launched(String),
    CopiedToClipboard(String),
    Deleted(String),
}

pub fn execute_action(kind: &ActionKind) -> Result<ActionOutcome> {
    #[cfg(target_os = "linux")]
    {
        crate::linux::execute_action(kind)
    }
    #[cfg(windows)]
    {
        crate::windows_impl::execute_action(kind)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err(crate::PlatformError::ActionFailed(format!(
            "unsupported platform for action: {kind:?}"
        )))
    }
}
