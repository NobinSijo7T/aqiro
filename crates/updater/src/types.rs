pub use aqiro_core::{UpdateChannel, UpdateCheckInterval, UpdateConfig as UpdatePreferences};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use thiserror::Error;

pub const GITHUB_OWNER: &str = "NobinSijo7T";
pub const GITHUB_REPO: &str = "aqiro";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/NobinSijo7T/aqiro/releases";
pub const GITHUB_LATEST_RELEASE_URL: &str = "https://github.com/NobinSijo7T/aqiro/releases/latest";

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("network request failed: {0}")]
    Network(String),
    #[error("GitHub API rate limit exceeded")]
    RateLimited { reset_unix: Option<i64> },
    #[error("unexpected GitHub API response ({status}): {body}")]
    ApiStatus { status: u16, body: String },
    #[error("invalid or untrusted release URL: {0}")]
    InvalidUrl(String),
    #[error("invalid semantic version '{0}'")]
    InvalidVersion(String),
    #[error("download incomplete: expected {expected} bytes, received {actual} bytes")]
    IncompleteDownload { expected: u64, actual: u64 },
    #[error("downloaded file checksum mismatch (expected {expected}, got {actual})")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("downloaded file failed integrity check: {0}")]
    InvalidExecutable(String),
    #[error("download cancelled by user")]
    Cancelled,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("metadata parse error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetPlatform {
    Windows,
    Linux,
    Other,
}

impl TargetPlatform {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Other => "Other",
        }
    }
}

pub struct PlatformDetector;

impl PlatformDetector {
    pub fn current() -> TargetPlatform {
        if cfg!(target_os = "windows") {
            TargetPlatform::Windows
        } else if cfg!(target_os = "linux") {
            TargetPlatform::Linux
        } else {
            TargetPlatform::Other
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetArch {
    X86_64,
    Aarch64,
    Other(String),
}

impl TargetArch {
    pub fn display_name(&self) -> &str {
        match self {
            Self::X86_64 => "x64",
            Self::Aarch64 => "arm64",
            Self::Other(s) => s.as_str(),
        }
    }
}

pub struct ArchitectureDetector;

impl ArchitectureDetector {
    pub fn current() -> TargetArch {
        match std::env::consts::ARCH {
            "x86_64" => TargetArch::X86_64,
            "aarch64" => TargetArch::Aarch64,
            other => TargetArch::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinuxPackageKind {
    Deb,
    Rpm,
    AppImage,
    Unknown,
}

impl LinuxPackageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Deb => "Debian/Ubuntu (.deb)",
            Self::Rpm => "Fedora/RPM (.rpm)",
            Self::AppImage => "AppImage",
            Self::Unknown => "Linux Archive / Manual Package",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    WindowsInstaller,
    WindowsPortable,
    Linux(LinuxPackageKind),
    Unknown,
}

impl InstallKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsInstaller => "Windows Installer (x64)",
            Self::WindowsPortable => "Windows Portable",
            Self::Linux(kind) => kind.label(),
            Self::Unknown => "Unknown",
        }
    }
}

pub struct PackageDetector;

impl PackageDetector {
    pub fn detect() -> InstallKind {
        let platform = PlatformDetector::current();
        let exe = std::env::current_exe().ok();
        let has_appimage = std::env::var_os("APPIMAGE").is_some();
        let program_files = std::env::var_os("ProgramFiles").map(std::path::PathBuf::from);
        let (has_deb, has_rpm) = if platform == TargetPlatform::Linux
            && exe
                .as_deref()
                .is_some_and(|p| p.starts_with("/usr/") || p.starts_with("/opt/"))
        {
            (
                command_succeeds("dpkg-query", &["-s", "aqiro"]),
                command_succeeds("rpm", &["-q", "aqiro"]),
            )
        } else {
            (false, false)
        };

        Self::detect_from(
            platform,
            has_appimage,
            exe.as_deref(),
            program_files.as_deref(),
            has_deb,
            has_rpm,
        )
    }

    pub fn detect_from(
        platform: TargetPlatform,
        has_appimage_env: bool,
        exe_path: Option<&Path>,
        program_files_dir: Option<&Path>,
        deb_installed: bool,
        rpm_installed: bool,
    ) -> InstallKind {
        match platform {
            TargetPlatform::Windows => {
                if let (Some(exe), Some(pf)) = (exe_path, program_files_dir) {
                    let exe_norm = exe.to_string_lossy().to_ascii_lowercase();
                    let pf_norm = pf.to_string_lossy().to_ascii_lowercase();
                    if !pf_norm.is_empty() && exe_norm.starts_with(&pf_norm) {
                        return InstallKind::WindowsInstaller;
                    }
                }
                if let Some(exe) = exe_path
                    && exe
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains("\\program files\\aqiro")
                {
                    return InstallKind::WindowsInstaller;
                }
                InstallKind::WindowsPortable
            }
            TargetPlatform::Linux => {
                if has_appimage_env
                    || exe_path.is_some_and(|p| {
                        p.to_string_lossy()
                            .to_ascii_lowercase()
                            .ends_with(".appimage")
                    })
                {
                    return InstallKind::Linux(LinuxPackageKind::AppImage);
                }
                if rpm_installed {
                    return InstallKind::Linux(LinuxPackageKind::Rpm);
                }
                if deb_installed {
                    return InstallKind::Linux(LinuxPackageKind::Deb);
                }
                InstallKind::Linux(LinuxPackageKind::Unknown)
            }
            TargetPlatform::Other => InstallKind::Unknown,
        }
    }
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub struct VersionComparator;

impl VersionComparator {
    pub fn parse(raw: &str) -> Result<semver::Version, UpdateError> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        semver::Version::parse(trimmed).map_err(|_| UpdateError::InvalidVersion(raw.to_string()))
    }

    pub fn is_newer(current: &str, candidate: &str) -> Result<bool, UpdateError> {
        let cur = Self::parse(current)?;
        let cand = Self::parse(candidate)?;
        Ok(cand > cur)
    }

    pub fn is_channel_eligible(
        version: &semver::Version,
        is_prerelease: bool,
        channel: UpdateChannel,
    ) -> bool {
        match channel {
            UpdateChannel::Stable => !is_prerelease && version.pre.is_empty(),
            UpdateChannel::Beta => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseMetadata {
    pub tag_name: String,
    pub version: String,
    pub is_prerelease: bool,
    pub is_draft: bool,
    pub published_at: String,
    pub release_notes: String,
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
    #[serde(default)]
    pub checksums: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateNotification {
    pub current_version: String,
    pub available_version: String,
    pub channel: UpdateChannel,
    pub is_prerelease: bool,
    pub published_at: String,
    pub release_notes: String,
    pub release_notes_summary: String,
    pub release_page_url: String,
    pub notes_url: String,
    pub recommended_asset: Option<ReleaseAsset>,
    pub install_kind: InstallKind,
    pub platform: TargetPlatform,
    pub guidance_message: String,
    pub download_size_bytes: Option<u64>,
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCacheSnapshot {
    pub checked_at: i64,
    pub last_successful_check: Option<i64>,
    pub latest_release: Option<ReleaseMetadata>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckOutcome {
    pub checked_at: i64,
    pub latest_release: Option<ReleaseMetadata>,
    pub notification: Option<UpdateNotification>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadResult {
    pub path: std::path::PathBuf,
    pub sha256: String,
    pub bytes: u64,
}
