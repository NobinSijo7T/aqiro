use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredApp {
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub icon_hint: Option<String>,
    pub source_path: PathBuf,
}

pub fn discover_applications() -> Vec<DiscoveredApp> {
    #[cfg(target_os = "linux")]
    {
        crate::linux::discover_applications()
    }
    #[cfg(windows)]
    {
        crate::windows_impl::discover_applications()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Vec::new()
    }
}
