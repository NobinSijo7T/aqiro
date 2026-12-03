use crate::types::{GITHUB_OWNER, GITHUB_REPO, UpdateError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use url::Url;

pub const APPROVED_RELEASE_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestArtifact {
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    pub size_bytes: u64,
    pub sha256: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub schema_version: u32,
    pub version: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub release_notes_url: Option<String>,
    #[serde(default)]
    pub signed: bool,
    #[serde(default)]
    pub artifacts: Vec<ManifestArtifact>,
}

pub fn validate_release_url(raw: &str) -> Result<Url, UpdateError> {
    let url = Url::parse(raw.trim()).map_err(|_| UpdateError::InvalidUrl(raw.to_string()))?;
    if url.scheme() != "https" {
        return Err(UpdateError::InvalidUrl(format!(
            "HTTPS required for release URLs: {raw}"
        )));
    }
    let Some(host) = url.host_str() else {
        return Err(UpdateError::InvalidUrl(raw.to_string()));
    };
    let host_lower = host.to_ascii_lowercase();
    if !APPROVED_RELEASE_HOSTS.iter().any(|h| *h == host_lower) {
        return Err(UpdateError::InvalidUrl(format!(
            "untrusted host '{host}' in release URL"
        )));
    }
    if host_lower == "github.com" {
        let expected_prefix = format!("/{GITHUB_OWNER}/{GITHUB_REPO}/");
        if !url.path().starts_with(&expected_prefix)
            && !url
                .path()
                .eq_ignore_ascii_case(&format!("/{GITHUB_OWNER}/{GITHUB_REPO}"))
        {
            return Err(UpdateError::InvalidUrl(format!(
                "GitHub path outside {GITHUB_OWNER}/{GITHUB_REPO}: {raw}"
            )));
        }
    }
    Ok(url)
}

pub fn parse_sha256sums(contents: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let raw_name = rest.trim().trim_start_matches('*');
        let file_name = Path::new(raw_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(raw_name);
        if !file_name.is_empty() {
            map.insert(file_name.to_string(), hash.to_ascii_lowercase());
        }
    }
    map
}

pub fn parse_update_manifest(raw: &str) -> Result<UpdateManifest, UpdateError> {
    Ok(serde_json::from_str::<UpdateManifest>(raw)?)
}

pub fn compute_file_sha256(path: &Path) -> Result<String, UpdateError> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex_out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex_out, "{b:02x}");
    }
    Ok(hex_out)
}

pub fn verify_downloaded_installer(
    path: &Path,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
    require_pe_header: bool,
) -> Result<String, UpdateError> {
    let meta = std::fs::metadata(path)?;
    let actual_size = meta.len();
    if actual_size == 0 {
        return Err(UpdateError::IncompleteDownload {
            expected: expected_size.unwrap_or(1),
            actual: 0,
        });
    }
    if let Some(exp_size) = expected_size
        && exp_size > 0
        && actual_size != exp_size
    {
        return Err(UpdateError::IncompleteDownload {
            expected: exp_size,
            actual: actual_size,
        });
    }

    if require_pe_header {
        let mut f = std::fs::File::open(path)?;
        let mut magic = [0u8; 2];
        if f.read_exact(&mut magic).is_err() || &magic != b"MZ" {
            return Err(UpdateError::InvalidExecutable(
                "file is not a valid Windows executable (missing MZ header)".to_string(),
            ));
        }
    }

    let actual_hash = compute_file_sha256(path)?;
    if let Some(exp_hash) = expected_sha256 {
        let normalized_exp = exp_hash.trim().to_ascii_lowercase();
        if !normalized_exp.is_empty() && actual_hash != normalized_exp {
            return Err(UpdateError::ChecksumMismatch {
                expected: normalized_exp,
                actual: actual_hash,
            });
        }
    }
    Ok(actual_hash)
}
