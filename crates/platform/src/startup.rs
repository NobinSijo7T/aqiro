use crate::error::Result;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupRegistrationState {
    Enabled(String),
    Disabled(String),
    Unsupported(String),
}

impl StartupRegistrationState {
    pub fn summary(&self) -> &str {
        match self {
            Self::Enabled(s) | Self::Disabled(s) | Self::Unsupported(s) => s.as_str(),
        }
    }
}

pub fn set_launch_at_login(enabled: bool) -> Result<StartupRegistrationState> {
    #[cfg(windows)]
    {
        crate::windows_impl::set_launch_at_login(enabled)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::set_launch_at_login(enabled)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = enabled;
        Ok(StartupRegistrationState::Unsupported(
            "Startup registration is not supported on this OS".to_string(),
        ))
    }
}

pub fn query_launch_at_login() -> Result<StartupRegistrationState> {
    #[cfg(windows)]
    {
        crate::windows_impl::query_launch_at_login()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::query_launch_at_login()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Ok(StartupRegistrationState::Unsupported(
            "Startup registration is not supported on this OS".to_string(),
        ))
    }
}

pub fn sync_launch_at_login_if_enabled(enabled_in_config: bool) -> Result<()> {
    #[cfg(windows)]
    {
        crate::windows_impl::sync_launch_at_login_if_enabled(enabled_in_config)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled_in_config;
        Ok(())
    }
}

pub fn prefers_reduced_motion() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        if std::env::var("AQIRO_REDUCED_MOTION")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        {
            return true;
        }
        #[cfg(windows)]
        {
            crate::windows_impl::prefers_reduced_motion()
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::prefers_reduced_motion()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    })
}
