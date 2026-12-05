pub mod checker;
pub mod downloader;
pub mod security;
pub mod types;

pub use checker::{UpdateChecker, select_asset_for_platform, summarize_release_notes};
pub use downloader::{UpdateDownloader, default_update_download_dir};
pub use security::{
    APPROVED_RELEASE_HOSTS, ManifestArtifact, UpdateManifest, compute_file_sha256,
    parse_sha256sums, parse_update_manifest, validate_release_url, verify_downloaded_installer,
};
pub use types::{
    ArchitectureDetector, DownloadProgress, DownloadResult, GITHUB_LATEST_RELEASE_URL,
    GITHUB_OWNER, GITHUB_RELEASES_URL, GITHUB_REPO, InstallKind, LinuxPackageKind, PackageDetector,
    PlatformDetector, ReleaseAsset, ReleaseMetadata, TargetArch, TargetPlatform,
    UpdateCacheSnapshot, UpdateChannel, UpdateCheckInterval, UpdateCheckOutcome, UpdateError,
    UpdateNotification, UpdatePreferences, VersionComparator,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn semantic_version_comparison_handles_multi_digit_and_prereleases() {
        assert!(VersionComparator::is_newer("1.9.0", "1.10.0").expect("semver"));
        assert!(VersionComparator::is_newer("v1.9.0", "v1.10.0").expect("semver"));
        assert!(!VersionComparator::is_newer("1.10.0", "1.9.0").expect("semver"));
        assert!(!VersionComparator::is_newer("1.2.3", "1.2.3").expect("semver"));
        assert!(VersionComparator::is_newer("1.0.0-beta.1", "1.0.0").expect("semver"));
        assert!(!VersionComparator::is_newer("1.0.0", "1.0.0-beta.1").expect("semver"));

        let stable_v = VersionComparator::parse("v1.2.0").expect("stable");
        let beta_v = VersionComparator::parse("v1.3.0-beta.1").expect("beta");
        assert!(VersionComparator::is_channel_eligible(
            &stable_v,
            false,
            UpdateChannel::Stable
        ));
        assert!(!VersionComparator::is_channel_eligible(
            &beta_v,
            true,
            UpdateChannel::Stable
        ));
        assert!(VersionComparator::is_channel_eligible(
            &beta_v,
            true,
            UpdateChannel::Beta
        ));
    }

    #[test]
    fn detects_linux_and_windows_package_types_accurately() {
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Linux,
                false,
                Some(Path::new("/usr/bin/aqiro")),
                None,
                false,
                true
            ),
            InstallKind::Linux(LinuxPackageKind::Rpm)
        );
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Linux,
                false,
                Some(Path::new("/usr/bin/aqiro")),
                None,
                true,
                false
            ),
            InstallKind::Linux(LinuxPackageKind::Deb)
        );
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Linux,
                true,
                Some(Path::new("/tmp/AQIRO.AppImage")),
                None,
                false,
                false
            ),
            InstallKind::Linux(LinuxPackageKind::AppImage)
        );
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Linux,
                false,
                Some(Path::new("/home/user/target/release/aqiro")),
                None,
                false,
                false
            ),
            InstallKind::Linux(LinuxPackageKind::Unknown)
        );
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Windows,
                false,
                Some(Path::new(r"C:\Program Files\AQIRO\AQIRO.exe")),
                Some(Path::new(r"C:\Program Files")),
                false,
                false
            ),
            InstallKind::WindowsInstaller
        );
        assert_eq!(
            PackageDetector::detect_from(
                TargetPlatform::Windows,
                false,
                Some(Path::new(r"D:\Portable\AQIRO\AQIRO.exe")),
                Some(Path::new(r"C:\Program Files")),
                false,
                false
            ),
            InstallKind::WindowsPortable
        );
    }

    #[test]
    fn enforces_https_and_approved_github_hosts() {
        assert!(
            validate_release_url("https://github.com/NobinSijo7T/aqiro/releases/latest").is_ok()
        );
        assert!(
            validate_release_url(
                "https://objects.githubusercontent.com/github-production-release-asset/foo"
            )
            .is_ok()
        );
        assert!(
            validate_release_url("http://github.com/NobinSijo7T/aqiro/releases/latest").is_err()
        );
        assert!(
            validate_release_url("https://evil.example.com/AQIRO-Setup-1.0.0-x64.exe").is_err()
        );
        assert!(validate_release_url("https://github.com/otheruser/repo/releases").is_err());
    }

    #[test]
    fn evaluates_releases_for_windows_and_linux_with_missing_assets_and_dismissal() {
        let mut prefs = UpdatePreferences::default();
        let checksum_installer = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let releases = vec![ReleaseMetadata {
            tag_name: "v1.10.0".to_string(),
            version: "1.10.0".to_string(),
            is_prerelease: false,
            is_draft: false,
            published_at: "2026-12-03T12:00:00Z".to_string(),
            release_notes: "## Improvements\n- Faster local OCR\n- Fix tray icon".to_string(),
            html_url: "https://github.com/NobinSijo7T/aqiro/releases/tag/v1.10.0".to_string(),
            assets: vec![
                ReleaseAsset {
                    name: "AQIRO-Setup-1.10.0-x64.exe".to_string(),
                    download_url: "https://github.com/NobinSijo7T/aqiro/releases/download/v1.10.0/AQIRO-Setup-1.10.0-x64.exe".to_string(),
                    size_bytes: 65_000_000,
                    sha256: Some(checksum_installer.to_string()),
                },
                ReleaseAsset {
                    name: "aqiro-1.10.0-1.x86_64.rpm".to_string(),
                    download_url: "https://github.com/NobinSijo7T/aqiro/releases/download/v1.10.0/aqiro-1.10.0-1.x86_64.rpm".to_string(),
                    size_bytes: 58_000_000,
                    sha256: None,
                },
            ],
            checksums: Default::default(),
        }];

        let checker = UpdateChecker::new("1.9.0", GITHUB_OWNER, GITHUB_REPO);

        // Windows finds installer + checksum
        let win_out = checker.evaluate_releases(
            &prefs,
            &releases,
            TargetPlatform::Windows,
            &TargetArch::X86_64,
            InstallKind::WindowsInstaller,
            false,
            1_000,
        );
        let win_notif = win_out.notification.expect("windows update notification");
        assert_eq!(win_notif.available_version, "1.10.0");
        assert_eq!(
            win_notif
                .recommended_asset
                .as_ref()
                .map(|a| a.name.as_str()),
            Some("AQIRO-Setup-1.10.0-x64.exe")
        );
        assert_eq!(
            win_notif.expected_sha256.as_deref(),
            Some(checksum_installer)
        );

        // Linux RPM finds .rpm asset cleanly
        let rpm_out = checker.evaluate_releases(
            &prefs,
            &releases,
            TargetPlatform::Linux,
            &TargetArch::X86_64,
            InstallKind::Linux(LinuxPackageKind::Rpm),
            false,
            1_000,
        );
        let rpm_notif = rpm_out.notification.expect("rpm update notification");
        assert_eq!(
            rpm_notif
                .recommended_asset
                .as_ref()
                .map(|a| a.name.as_str()),
            Some("aqiro-1.10.0-1.x86_64.rpm")
        );

        // Linux DEB has NO .deb asset in release: never invents URL, redirects to Releases page
        let deb_out = checker.evaluate_releases(
            &prefs,
            &releases,
            TargetPlatform::Linux,
            &TargetArch::X86_64,
            InstallKind::Linux(LinuxPackageKind::Deb),
            false,
            1_000,
        );
        let deb_notif = deb_out.notification.expect("deb fallback notification");
        assert!(deb_notif.recommended_asset.is_none());
        assert_eq!(
            deb_notif.release_page_url,
            "https://github.com/NobinSijo7T/aqiro/releases/tag/v1.10.0"
        );

        // Dismissing hides auto-check notification, manual check still surfaces it
        prefs.dismissed_update_version = Some("1.10.0".to_string());
        let dismissed_out = checker.evaluate_releases(
            &prefs,
            &releases,
            TargetPlatform::Windows,
            &TargetArch::X86_64,
            InstallKind::WindowsInstaller,
            false,
            1_000,
        );
        assert!(dismissed_out.notification.is_none());
        let manual_out = checker.evaluate_releases(
            &prefs,
            &releases,
            TargetPlatform::Windows,
            &TargetArch::X86_64,
            InstallKind::WindowsInstaller,
            true,
            1_000,
        );
        assert!(manual_out.notification.is_some());
    }

    #[test]
    fn rejects_incomplete_corrupt_or_mismatched_downloads() {
        let dir = std::env::temp_dir().join(format!("aqiro-upd-sec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        let empty_path = dir.join("empty.exe");
        std::fs::write(&empty_path, b"").expect("write empty");
        assert!(matches!(
            verify_downloaded_installer(&empty_path, Some(10), None, true),
            Err(UpdateError::IncompleteDownload { .. })
        ));

        let html_bytes = b"<html>404</html>";
        let non_pe = dir.join("html_error.exe");
        std::fs::write(&non_pe, html_bytes).expect("write html");
        assert!(matches!(
            verify_downloaded_installer(&non_pe, Some(html_bytes.len() as u64), None, true),
            Err(UpdateError::InvalidExecutable(_))
        ));

        let pe_payload = b"MZ_FAKE_INNO_PAYLOAD";
        let valid_pe = dir.join("AQIRO-Setup-1.0.0-x64.exe");
        {
            let mut f = std::fs::File::create(&valid_pe).expect("create");
            f.write_all(pe_payload).expect("write");
        }
        let actual = compute_file_sha256(&valid_pe).expect("sha256");
        assert!(
            verify_downloaded_installer(
                &valid_pe,
                Some(pe_payload.len() as u64),
                Some(&actual),
                true
            )
            .is_ok()
        );
        assert!(matches!(
            verify_downloaded_installer(
                &valid_pe,
                Some(pe_payload.len() as u64),
                Some("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"),
                true
            ),
            Err(UpdateError::ChecksumMismatch { .. })
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_sha256sums_and_auto_check_interval() {
        let parsed = parse_sha256sums(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  AQIRO-Setup-1.0.0-x64.exe\n\
             bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *aqiro-1.0.0-1.x86_64.rpm\n",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed.get("AQIRO-Setup-1.0.0-x64.exe").map(String::as_str),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );

        let mut prefs = UpdatePreferences {
            last_update_check: Some(1_000),
            ..Default::default()
        };
        assert!(!UpdateChecker::should_auto_check(&prefs, 1_000 + 3600));
        assert!(UpdateChecker::should_auto_check(&prefs, 1_000 + 86_400));
        prefs.automatic_update_checks = false;
        assert!(!UpdateChecker::should_auto_check(&prefs, 1_000 + 90_000));
    }

    #[test]
    fn mock_http_checker_handles_release_manifest_rate_limit_and_streaming_download() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");

        rt.block_on(async {
            let payload_bytes = b"MZ_SIMULATED_WINDOWS_INSTALLER_PAYLOAD_1234567890".to_vec();
            let tmp_dir = std::env::temp_dir().join(format!("aqiro-upd-mock-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&tmp_dir);
            std::fs::create_dir_all(&tmp_dir).expect("mkdir");
            let seed_file = tmp_dir.join("seed.exe");
            std::fs::write(&seed_file, &payload_bytes).expect("seed");
            let expected_sha = compute_file_sha256(&seed_file).expect("sha");

            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("addr");
            let base = format!("http://{addr}");

            let payload_clone = payload_bytes.clone();
            let sha_clone = expected_sha.clone();
            let base_clone = base.clone();

            let server = tokio::spawn(async move {
                // Serve 4 requests: releases JSON, SHA256SUMS, installer download, rate-limit 429
                for req_idx in 0..4 {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.contains("GET /repos/") && req_idx < 3 {
                        let json = serde_json::json!([{
                            "tag_name": "v2.0.0",
                            "prerelease": false,
                            "draft": false,
                            "published_at": "2026-12-03T12:00:00Z",
                            "body": "Release 2.0.0 highlights",
                            "html_url": format!("{base_clone}/releases/tag/v2.0.0"),
                            "assets": [
                                {
                                    "name": "AQIRO-Setup-2.0.0-x64.exe",
                                    "browser_download_url": format!("{base_clone}/download/AQIRO-Setup-2.0.0-x64.exe"),
                                    "size": payload_clone.len()
                                },
                                {
                                    "name": "SHA256SUMS",
                                    "browser_download_url": format!("{base_clone}/download/SHA256SUMS"),
                                    "size": 120
                                }
                            ]
                        }])
                        .to_string();
                        let reply = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            json.len(),
                            json
                        );
                        let _ = stream.write_all(reply.as_bytes()).await;
                    } else if req.contains("SHA256SUMS") {
                        let sums = format!("{sha_clone}  AQIRO-Setup-2.0.0-x64.exe\n");
                        let reply = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sums.len(),
                            sums
                        );
                        let _ = stream.write_all(reply.as_bytes()).await;
                    } else if req.contains("AQIRO-Setup-2.0.0-x64.exe") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload_clone.len()
                        );
                        let _ = stream.write_all(hdr.as_bytes()).await;
                        let _ = stream.write_all(&payload_clone).await;
                    } else {
                        let reply = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 10\r\nConnection: close\r\n\r\nrate limit";
                        let _ = stream.write_all(reply.as_bytes()).await;
                    }
                }
            });

            let checker = UpdateChecker::new("1.0.0", GITHUB_OWNER, GITHUB_REPO)
                .with_test_api_base(&base);
            let prefs = UpdatePreferences::default();
            let cache_path = tmp_dir.join("update_cache.json");
            let outcome = checker
                .check_for_updates_for(
                    &prefs,
                    true,
                    Some(&cache_path),
                    TargetPlatform::Windows,
                    TargetArch::X86_64,
                    InstallKind::WindowsInstaller,
                )
                .await
                .expect("mock release check");
            let notif = outcome.notification.expect("expected update");
            assert_eq!(notif.available_version, "2.0.0");
            assert_eq!(notif.expected_sha256.as_deref(), Some(expected_sha.as_str()));
            assert!(cache_path.exists());

            let downloader = UpdateDownloader::for_tests();
            let cancel = AtomicBool::new(false);
            let mut progress_events = 0usize;
            let dl_res = downloader
                .download_verified(
                    notif.recommended_asset.as_ref().expect("asset"),
                    notif.expected_sha256.as_deref(),
                    &tmp_dir.join("dl"),
                    &cancel,
                    |_| progress_events += 1,
                )
                .await
                .expect("verified download");
            assert!(progress_events >= 1);
            assert_eq!(dl_res.sha256, expected_sha);
            assert!(dl_res.path.exists());

            // Request #4 hits 429 rate limit
            let rate_err = checker
                .check_for_updates_for(
                    &prefs,
                    true,
                    Some(&cache_path),
                    TargetPlatform::Linux,
                    TargetArch::X86_64,
                    InstallKind::Linux(LinuxPackageKind::Rpm),
                )
                .await;
            assert!(matches!(rate_err, Err(UpdateError::RateLimited { .. })));

            let _ = server.await;
            let _ = std::fs::remove_dir_all(&tmp_dir);
        });
    }
}
