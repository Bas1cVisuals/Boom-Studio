pub mod download;
pub mod install;
pub mod manifest;
pub mod verify;

use crate::config::AppConfig;
use crate::ui::AppEvent;
use crate::updater::download::{
    download_and_verify_asset, fetch_small_bytes, EndpointRole, MAX_MANIFEST_BYTES,
};
use crate::updater::install::{detect_install_mode, InstallMode};
use crate::updater::manifest::{
    parse_and_validate_manifest, ManifestEval, UpdateChannel, VerifiedRelease,
};
use crate::updater::verify::{configured_production_source, verify_manifest_signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tao::event_loop::EventLoopProxy;

const DAY_SECS: u64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateFrequency {
    #[default]
    Daily,
    Weekly,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub auto_check: UpdateFrequency,
    pub last_checked_at: u64,
    pub skipped_version: Option<String>,
    pub channel: UpdateChannel,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            auto_check: UpdateFrequency::Daily,
            last_checked_at: 0,
            skipped_version: None,
            channel: UpdateChannel::Stable,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UpdateState {
    Idle,
    NotConfigured {
        reason: String,
    },
    Checking,
    UpToDate {
        checked_at: u64,
    },
    Available {
        version: String,
        published_at: String,
        release_notes: String,
        asset_key: String,
        asset_name: String,
        asset_size: u64,
    },
    Downloading {
        version: String,
        received_bytes: u64,
        total_bytes: u64,
    },
    Verifying {
        version: String,
    },
    ReadyToInstall {
        version: String,
        staged_path: String,
        can_auto_install: bool,
        action_hint: String,
    },
    Cancelled,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct UiUpdateInfo {
    pub install_mode: InstallMode,
    pub install_mode_label: &'static str,
    pub config: UpdateConfig,
    pub state: UpdateState,
}

#[derive(Debug, Clone)]
pub struct ActiveOffer {
    pub release: VerifiedRelease,
    pub asset_name: String,
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub staged_path: PathBuf,
    pub expected_sha256: String,
    pub expected_size: u64,
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn should_auto_check(freq: UpdateFrequency, last_checked_at: u64, now_epoch: u64) -> bool {
    match freq {
        UpdateFrequency::Manual => false,
        UpdateFrequency::Daily => {
            last_checked_at == 0 || now_epoch.saturating_sub(last_checked_at) >= DAY_SECS
        }
        UpdateFrequency::Weekly => {
            last_checked_at == 0 || now_epoch.saturating_sub(last_checked_at) >= DAY_SECS * 7
        }
    }
}

pub fn spawn_update_check_worker(
    channel: UpdateChannel,
    manual: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    std::thread::spawn(move || {
        let source = match configured_production_source() {
            Ok(s) => s,
            Err(reason) => {
                let _ = proxy.send_event(AppEvent::UpdateCheckCompleted {
                    manual,
                    result: Err(UpdateCheckFailure::NotConfigured(reason)),
                });
                return;
            }
        };

        let result = (|| -> Result<ManifestEval, UpdateCheckFailure> {
            let manifest_bytes = fetch_small_bytes(
                &source.manifest_url,
                EndpointRole::Manifest,
                MAX_MANIFEST_BYTES,
            )
            .map_err(UpdateCheckFailure::Failed)?;
            let sig_bytes = fetch_small_bytes(&source.signature_url, EndpointRole::Manifest, 4096)
                .map_err(UpdateCheckFailure::Failed)?;

            verify_manifest_signature(&manifest_bytes, &sig_bytes, &source.verifying_key)
                .map_err(UpdateCheckFailure::Failed)?;

            let current_ver = Version::parse(env!("CARGO_PKG_VERSION"))
                .map_err(|e| UpdateCheckFailure::Failed(format!("Invalid build semver: {e}")))?;
            let mode = detect_install_mode();

            parse_and_validate_manifest(
                &manifest_bytes,
                &current_ver,
                channel,
                std::env::consts::OS,
                std::env::consts::ARCH,
                mode,
            )
            .map_err(UpdateCheckFailure::Failed)
        })();

        let _ = proxy.send_event(AppEvent::UpdateCheckCompleted { manual, result });
    });
}

#[derive(Debug, Clone)]
pub enum UpdateCheckFailure {
    NotConfigured(String),
    Failed(String),
}

pub fn spawn_update_download_worker(
    offer: ActiveOffer,
    cancel_flag: Arc<AtomicBool>,
    proxy: EventLoopProxy<AppEvent>,
) {
    std::thread::spawn(move || {
        let staging_dir = AppConfig::data_dir().join("updates");
        let version = offer.release.version.to_string();
        let ver_for_prog = version.clone();
        let progress_proxy = proxy.clone();

        let res = download_and_verify_asset(
            &offer.release.asset.url,
            &staging_dir,
            &offer.asset_name,
            &offer.release.asset.sha256,
            offer.release.asset.size,
            &cancel_flag,
            move |received, total| {
                let _ = progress_proxy.send_event(AppEvent::UpdateDownloadProgress {
                    version: ver_for_prog.clone(),
                    received_bytes: received,
                    total_bytes: total,
                });
            },
        );

        match res {
            Ok(staged_path) => {
                let _ = proxy.send_event(AppEvent::UpdateDownloadCompleted {
                    version,
                    staged_path: Some(staged_path),
                    expected_sha256: offer.release.asset.sha256,
                    expected_size: offer.release.asset.size,
                    cancelled: false,
                    error: None,
                });
            }
            Err(err) if err == "cancelled" => {
                let _ = proxy.send_event(AppEvent::UpdateDownloadCompleted {
                    version,
                    staged_path: None,
                    expected_sha256: String::new(),
                    expected_size: 0,
                    cancelled: true,
                    error: None,
                });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::UpdateDownloadCompleted {
                    version,
                    staged_path: None,
                    expected_sha256: String::new(),
                    expected_size: 0,
                    cancelled: false,
                    error: Some(err),
                });
            }
        }
    });
}

pub fn filename_from_url(url: &str, fallback_key: &str) -> String {
    url.split(['?', '#'])
        .next()
        .and_then(|base| base.rsplit('/').next())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{fallback_key}.bin"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduling_respects_daily_weekly_and_manual_frequencies() {
        let now = 1_700_000_000u64;
        assert!(!should_auto_check(UpdateFrequency::Manual, 0, now));
        assert!(!should_auto_check(
            UpdateFrequency::Manual,
            now - 999_999,
            now
        ));

        assert!(should_auto_check(UpdateFrequency::Daily, 0, now));
        assert!(!should_auto_check(UpdateFrequency::Daily, now - 3600, now));
        assert!(should_auto_check(
            UpdateFrequency::Daily,
            now - DAY_SECS,
            now
        ));

        assert!(should_auto_check(UpdateFrequency::Weekly, 0, now));
        assert!(!should_auto_check(
            UpdateFrequency::Weekly,
            now - DAY_SECS * 2,
            now
        ));
        assert!(should_auto_check(
            UpdateFrequency::Weekly,
            now - DAY_SECS * 7,
            now
        ));
    }

    #[test]
    fn extracts_safe_asset_filename_from_release_url() {
        assert_eq!(
            filename_from_url(
                "https://github.com/Bas1cVisuals/AuraPaper/releases/download/v0.2.1/AuraPaper-Setup-x86_64.exe",
                "windows-x86_64-installer"
            ),
            "AuraPaper-Setup-x86_64.exe"
        );
    }
}
