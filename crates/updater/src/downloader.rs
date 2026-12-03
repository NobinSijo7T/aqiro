use crate::security::{validate_release_url, verify_downloaded_installer};
use crate::types::{DownloadProgress, DownloadResult, ReleaseAsset, UpdateError};
use futures_util::StreamExt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct UpdateDownloader {
    allow_insecure_test_url: bool,
}

impl Default for UpdateDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateDownloader {
    pub fn new() -> Self {
        Self {
            allow_insecure_test_url: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self {
            allow_insecure_test_url: true,
        }
    }

    pub async fn download_verified<F>(
        &self,
        asset: &ReleaseAsset,
        expected_sha256: Option<&str>,
        dest_dir: &Path,
        cancel_flag: &AtomicBool,
        mut on_progress: F,
    ) -> Result<DownloadResult, UpdateError>
    where
        F: FnMut(DownloadProgress),
    {
        if !self.allow_insecure_test_url {
            validate_release_url(&asset.download_url)?;
        }

        let safe_name = sanitize_asset_filename(&asset.name);
        if safe_name.is_empty() {
            return Err(UpdateError::InvalidUrl(
                "release asset has empty or invalid filename".to_string(),
            ));
        }

        std::fs::create_dir_all(dest_dir)?;
        let part_path = dest_dir.join(format!("{safe_name}.{}.part", std::process::id()));
        let final_path = dest_dir.join(&safe_name);
        let _ = std::fs::remove_file(&part_path);

        let res = self
            .stream_and_verify(
                asset,
                expected_sha256,
                &part_path,
                &final_path,
                cancel_flag,
                &mut on_progress,
            )
            .await;

        if res.is_err() {
            let _ = std::fs::remove_file(&part_path);
        }
        res
    }

    async fn stream_and_verify<F>(
        &self,
        asset: &ReleaseAsset,
        expected_sha256: Option<&str>,
        part_path: &Path,
        final_path: &Path,
        cancel_flag: &AtomicBool,
        on_progress: &mut F,
    ) -> Result<DownloadResult, UpdateError>
    where
        F: FnMut(DownloadProgress),
    {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("AQIRO/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| UpdateError::Network(e.to_string()))?;

        let resp = client
            .get(&asset.download_url)
            .send()
            .await
            .map_err(|e| UpdateError::Network(e.to_string()))?;

        if !self.allow_insecure_test_url {
            validate_release_url(resp.url().as_str())?;
        }

        if !resp.status().is_success() {
            return Err(UpdateError::ApiStatus {
                status: resp.status().as_u16(),
                body: format!("download failed for {}", asset.name),
            });
        }

        let expected_size = resp
            .content_length()
            .or((asset.size_bytes > 0).then_some(asset.size_bytes));
        let mut file = std::fs::File::create(part_path)?;
        let mut downloaded_bytes = 0u64;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(UpdateError::Cancelled);
            }
            let chunk = chunk_res.map_err(|e| UpdateError::Network(e.to_string()))?;
            file.write_all(&chunk)?;
            downloaded_bytes = downloaded_bytes.saturating_add(chunk.len() as u64);
            on_progress(DownloadProgress {
                downloaded_bytes,
                total_bytes: expected_size,
            });
        }
        file.flush()?;
        drop(file);

        let require_pe_header = final_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));

        let sha256 = verify_downloaded_installer(
            part_path,
            expected_size,
            expected_sha256,
            require_pe_header,
        )?;

        if final_path.exists() {
            let _ = std::fs::remove_file(final_path);
        }
        std::fs::rename(part_path, final_path)?;

        Ok(DownloadResult {
            path: final_path.to_path_buf(),
            sha256,
            bytes: downloaded_bytes,
        })
    }
}

pub fn default_update_download_dir() -> PathBuf {
    std::env::temp_dir().join("aqiro-updates")
}

fn sanitize_asset_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim();
    base.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect()
}
