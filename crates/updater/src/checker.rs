use crate::security::{parse_sha256sums, parse_update_manifest, validate_release_url};
use crate::types::{
    ArchitectureDetector, GITHUB_OWNER, GITHUB_RELEASES_URL, GITHUB_REPO, InstallKind,
    LinuxPackageKind, PackageDetector, PlatformDetector, ReleaseAsset, ReleaseMetadata, TargetArch,
    TargetPlatform, UpdateCacheSnapshot, UpdateChannel, UpdateCheckOutcome, UpdateError,
    UpdateNotification, UpdatePreferences, VersionComparator,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

const MAX_METADATA_ASSET_BYTES: usize = 256 * 1024;
const DEFAULT_API_BASE: &str = "https://api.github.com";

#[derive(Debug, Deserialize)]
struct GithubAssetJson {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseJson {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAssetJson>,
}

pub struct UpdateChecker {
    current_version: String,
    owner: String,
    repo: String,
    api_base: String,
    allow_insecure_test_base: bool,
}

impl Default for UpdateChecker {
    fn default() -> Self {
        Self::new(env!("CARGO_PKG_VERSION"), GITHUB_OWNER, GITHUB_REPO)
    }
}

impl UpdateChecker {
    pub fn new(
        current_version: impl Into<String>,
        owner: impl Into<String>,
        repo: impl Into<String>,
    ) -> Self {
        Self {
            current_version: current_version.into(),
            owner: owner.into(),
            repo: repo.into(),
            api_base: DEFAULT_API_BASE.to_string(),
            allow_insecure_test_base: false,
        }
    }

    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into().trim_end_matches('/').to_string();
        self
    }

    #[cfg(test)]
    pub(crate) fn with_test_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into().trim_end_matches('/').to_string();
        self.allow_insecure_test_base = true;
        self
    }

    pub fn releases_page_url(&self) -> String {
        format!(
            "https://github.com/{}/{}/releases/latest",
            self.owner, self.repo
        )
    }

    pub fn should_auto_check(prefs: &UpdatePreferences, now_unix: i64) -> bool {
        if !prefs.automatic_update_checks {
            return false;
        }
        let Some(last) = prefs.last_update_check else {
            return true;
        };
        if now_unix < last {
            return false;
        }
        now_unix.saturating_sub(last) >= prefs.update_check_interval.interval_seconds()
    }

    pub fn load_cache(path: &Path) -> Option<UpdateCacheSnapshot> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<UpdateCacheSnapshot>(&raw).ok()
    }

    pub fn save_cache(path: &Path, snapshot: &UpdateCacheSnapshot) -> Result<(), UpdateError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(snapshot)?;
        std::fs::write(&tmp, payload)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub async fn check_for_updates(
        &self,
        prefs: &UpdatePreferences,
        manual: bool,
        cache_path: Option<&Path>,
    ) -> Result<UpdateCheckOutcome, UpdateError> {
        let platform = PlatformDetector::current();
        let arch = ArchitectureDetector::current();
        let install_kind = PackageDetector::detect();
        self.check_for_updates_for(prefs, manual, cache_path, platform, arch, install_kind)
            .await
    }

    pub async fn check_for_updates_for(
        &self,
        prefs: &UpdatePreferences,
        manual: bool,
        cache_path: Option<&Path>,
        platform: TargetPlatform,
        arch: TargetArch,
        install_kind: InstallKind,
    ) -> Result<UpdateCheckOutcome, UpdateError> {
        let now_unix = chrono::Utc::now().timestamp();
        let endpoint = format!(
            "{}/repos/{}/{}/releases?per_page=12",
            self.api_base, self.owner, self.repo
        );
        if !self.allow_insecure_test_base {
            validate_release_url(&endpoint)?;
        }

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .user_agent(format!("AQIRO/{}", self.current_version))
            .build()
            .map_err(|e| UpdateError::Network(e.to_string()))?;

        let resp = match client
            .get(&endpoint)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let err = UpdateError::Network(err.to_string());
                self.record_error_cache(cache_path, now_unix, &err);
                return Err(err);
            }
        };

        let status = resp.status();
        let rate_remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let rate_reset = resp
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok());

        if status.as_u16() == 429
            || (status.as_u16() == 403 && rate_remaining.as_deref() == Some("0"))
        {
            let err = UpdateError::RateLimited {
                reset_unix: rate_reset,
            };
            self.record_error_cache(cache_path, now_unix, &err);
            return Err(err);
        }

        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let snippet = body.chars().take(240).collect::<String>();
            let err = UpdateError::ApiStatus {
                status: status.as_u16(),
                body: snippet,
            };
            self.record_error_cache(cache_path, now_unix, &err);
            return Err(err);
        }

        let body_bytes = resp
            .bytes()
            .await
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        let raw_releases: Vec<GithubReleaseJson> = serde_json::from_slice(&body_bytes)?;
        let mut releases: Vec<ReleaseMetadata> = raw_releases
            .into_iter()
            .filter(|r| !r.draft)
            .filter_map(|r| {
                let parsed = VersionComparator::parse(&r.tag_name).ok()?;
                let html_url =
                    if validate_release_url(&r.html_url).is_ok() || self.allow_insecure_test_base {
                        r.html_url
                    } else {
                        GITHUB_RELEASES_URL.to_string()
                    };
                let assets = r
                    .assets
                    .into_iter()
                    .filter(|a| {
                        self.allow_insecure_test_base
                            || validate_release_url(&a.browser_download_url).is_ok()
                    })
                    .map(|a| ReleaseAsset {
                        name: a.name,
                        download_url: a.browser_download_url,
                        size_bytes: a.size,
                        sha256: None,
                    })
                    .collect();
                Some(ReleaseMetadata {
                    tag_name: r.tag_name,
                    version: parsed.to_string(),
                    is_prerelease: r.prerelease || !parsed.pre.is_empty(),
                    is_draft: false,
                    published_at: r.published_at.unwrap_or_default(),
                    release_notes: r.body.unwrap_or_default(),
                    html_url,
                    assets,
                    checksums: BTreeMap::new(),
                })
            })
            .collect();

        if let Some(best_idx) = self.pick_best_release_index(&releases, prefs.update_channel, true)
        {
            self.hydrate_checksums(&client, &mut releases[best_idx])
                .await;
        }

        let outcome = self.evaluate_releases(
            prefs,
            &releases,
            platform,
            &arch,
            install_kind,
            manual,
            now_unix,
        );

        if let Some(path) = cache_path {
            let _ = Self::save_cache(
                path,
                &UpdateCacheSnapshot {
                    checked_at: now_unix,
                    last_successful_check: Some(now_unix),
                    latest_release: outcome.latest_release.clone(),
                    last_error: None,
                },
            );
        }

        Ok(outcome)
    }

    fn record_error_cache(&self, cache_path: Option<&Path>, now_unix: i64, err: &UpdateError) {
        let Some(path) = cache_path else {
            return;
        };
        let prev = Self::load_cache(path);
        let _ = Self::save_cache(
            path,
            &UpdateCacheSnapshot {
                checked_at: now_unix,
                last_successful_check: prev.and_then(|p| p.last_successful_check),
                latest_release: None,
                last_error: Some(err.to_string()),
            },
        );
    }

    async fn hydrate_checksums(&self, client: &reqwest::Client, release: &mut ReleaseMetadata) {
        let manifest_url = release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("update-manifest.json"))
            .map(|a| a.download_url.clone());

        if let Some(url) = manifest_url
            && let Some(text) = self.fetch_bounded_text(client, &url).await
            && let Ok(manifest) = parse_update_manifest(&text)
        {
            for art in manifest.artifacts {
                if art.sha256.len() == 64 && art.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                    release
                        .checksums
                        .insert(art.name, art.sha256.to_ascii_lowercase());
                }
            }
        }

        for sums_name in ["SHA256SUMS", "SHA256SUMS.windows.txt"] {
            if let Some(sums_url) = release
                .assets
                .iter()
                .find(|a| a.name == sums_name)
                .map(|a| a.download_url.clone())
                && let Some(text) = self.fetch_bounded_text(client, &sums_url).await
            {
                for (k, v) in parse_sha256sums(&text) {
                    release.checksums.entry(k).or_insert(v);
                }
            }
        }

        for asset in &mut release.assets {
            if asset.sha256.is_none() {
                asset.sha256 = release.checksums.get(&asset.name).cloned();
            }
        }
    }

    async fn fetch_bounded_text(&self, client: &reqwest::Client, url: &str) -> Option<String> {
        if !self.allow_insecure_test_base && validate_release_url(url).is_err() {
            return None;
        }
        let resp = client.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        if bytes.len() > MAX_METADATA_ASSET_BYTES {
            return None;
        }
        String::from_utf8(bytes.to_vec()).ok()
    }

    fn pick_best_release_index(
        &self,
        releases: &[ReleaseMetadata],
        channel: UpdateChannel,
        must_be_newer: bool,
    ) -> Option<usize> {
        let cur = VersionComparator::parse(&self.current_version).ok()?;
        let mut best: Option<(usize, semver::Version)> = None;
        for (idx, rel) in releases.iter().enumerate() {
            if rel.is_draft {
                continue;
            }
            let Ok(ver) = VersionComparator::parse(&rel.version) else {
                continue;
            };
            if !VersionComparator::is_channel_eligible(&ver, rel.is_prerelease, channel) {
                continue;
            }
            if must_be_newer && ver <= cur {
                continue;
            }
            if best.as_ref().is_none_or(|(_, b)| ver > *b) {
                best = Some((idx, ver));
            }
        }
        best.map(|(idx, _)| idx)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_releases(
        &self,
        prefs: &UpdatePreferences,
        releases: &[ReleaseMetadata],
        platform: TargetPlatform,
        arch: &TargetArch,
        install_kind: InstallKind,
        ignore_dismissed: bool,
        now_unix: i64,
    ) -> UpdateCheckOutcome {
        let latest_any_idx = self.pick_best_release_index(releases, prefs.update_channel, false);
        let latest_release = latest_any_idx.map(|idx| releases[idx].clone());

        let Some(newer_idx) = self.pick_best_release_index(releases, prefs.update_channel, true)
        else {
            return UpdateCheckOutcome {
                checked_at: now_unix,
                latest_release,
                notification: None,
            };
        };

        let rel = &releases[newer_idx];
        if !ignore_dismissed
            && prefs.dismissed_update_version.as_deref().is_some_and(|d| {
                VersionComparator::parse(d).ok() == VersionComparator::parse(&rel.version).ok()
            })
        {
            return UpdateCheckOutcome {
                checked_at: now_unix,
                latest_release: Some(rel.clone()),
                notification: None,
            };
        }

        let recommended_asset = select_asset_for_platform(rel, platform, arch, install_kind);
        let expected_sha256 = recommended_asset.as_ref().and_then(|a| {
            a.sha256
                .clone()
                .or_else(|| rel.checksums.get(&a.name).cloned())
        });
        let download_size_bytes = recommended_asset.as_ref().map(|a| a.size_bytes);
        let release_page_url = if rel.html_url.trim().is_empty() {
            self.releases_page_url()
        } else {
            rel.html_url.clone()
        };
        let guidance_message = build_platform_guidance(
            platform,
            install_kind,
            recommended_asset.as_ref(),
            &release_page_url,
        );
        let release_notes_summary = summarize_release_notes(&rel.release_notes);

        let notification = UpdateNotification {
            current_version: self.current_version.clone(),
            available_version: rel.version.clone(),
            channel: prefs.update_channel,
            is_prerelease: rel.is_prerelease,
            published_at: rel.published_at.clone(),
            release_notes: rel.release_notes.clone(),
            release_notes_summary,
            release_page_url: release_page_url.clone(),
            notes_url: release_page_url,
            recommended_asset,
            install_kind,
            platform,
            guidance_message,
            download_size_bytes,
            expected_sha256,
        };

        UpdateCheckOutcome {
            checked_at: now_unix,
            latest_release: Some(rel.clone()),
            notification: Some(notification),
        }
    }
}

pub fn select_asset_for_platform(
    release: &ReleaseMetadata,
    platform: TargetPlatform,
    arch: &TargetArch,
    install_kind: InstallKind,
) -> Option<ReleaseAsset> {
    let is_arm = matches!(arch, TargetArch::Aarch64);
    let matches_arch = |lower: &str| {
        if is_arm {
            lower.contains("arm64") || lower.contains("aarch64")
        } else {
            lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64")
        }
    };

    match platform {
        TargetPlatform::Windows => {
            // Prefer exact standard Inno Setup installer matching architecture
            release
                .assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    l.ends_with(".exe") && l.contains("setup") && matches_arch(&l)
                })
                .or_else(|| {
                    release.assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.ends_with(".exe") && !is_arm
                    })
                })
                .cloned()
        }
        TargetPlatform::Linux => {
            let pkg = match install_kind {
                InstallKind::Linux(k) => k,
                _ => LinuxPackageKind::Unknown,
            };
            match pkg {
                LinuxPackageKind::Deb => release
                    .assets
                    .iter()
                    .find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.ends_with(".deb") && matches_arch(&l)
                    })
                    .cloned(),
                LinuxPackageKind::Rpm => release
                    .assets
                    .iter()
                    .find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.ends_with(".rpm") && matches_arch(&l)
                    })
                    .cloned(),
                LinuxPackageKind::AppImage => release
                    .assets
                    .iter()
                    .find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.ends_with(".appimage") && matches_arch(&l)
                    })
                    .cloned(),
                LinuxPackageKind::Unknown => None,
            }
        }
        TargetPlatform::Other => None,
    }
}

fn build_platform_guidance(
    platform: TargetPlatform,
    install_kind: InstallKind,
    asset: Option<&ReleaseAsset>,
    release_page_url: &str,
) -> String {
    match platform {
        TargetPlatform::Windows => {
            if let Some(a) = asset {
                format!(
                    "Installer ready via GitHub Releases: {} (verified by SHA-256 checksum before launch).",
                    a.name
                )
            } else {
                format!(
                    "No matching Windows installer asset found in this release. Visit {release_page_url} to download manually."
                )
            }
        }
        TargetPlatform::Linux => match (install_kind, asset) {
            (InstallKind::Linux(LinuxPackageKind::Deb), Some(a)) => format!(
                "Detected Debian/Ubuntu (.deb) installation. Download {} from the GitHub Releases page and install it manually.",
                a.name
            ),
            (InstallKind::Linux(LinuxPackageKind::Rpm), Some(a)) => format!(
                "Detected Fedora/RPM (.rpm) installation. Download {} from the GitHub Releases page and install it manually.",
                a.name
            ),
            (InstallKind::Linux(LinuxPackageKind::AppImage), Some(a)) => format!(
                "Detected AppImage installation. Download {} from the GitHub Releases page.",
                a.name
            ),
            _ => format!(
                "Linux updates are installed manually using the package appropriate for your distribution from {release_page_url}."
            ),
        },
        TargetPlatform::Other => format!("Download the latest release from {release_page_url}."),
    }
}

pub fn summarize_release_notes(notes: &str) -> String {
    let lines: Vec<&str> = notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("---"))
        .take(4)
        .collect();
    if lines.is_empty() {
        return "See the GitHub Releases page for full changelog details.".to_string();
    }
    let joined = lines.join(" • ");
    if joined.chars().count() > 240 {
        let mut s: String = joined.chars().take(237).collect();
        s.push_str("...");
        s
    } else {
        joined
    }
}
