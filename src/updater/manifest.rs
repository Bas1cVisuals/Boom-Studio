use crate::updater::download::{validate_release_url, EndpointRole, MAX_DOWNLOAD_BYTES};
use crate::updater::install::InstallMode;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestAsset {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub schema_version: u32,
    pub channel: UpdateChannel,
    pub version: String,
    pub published_at: String,
    #[serde(default)]
    pub min_supported_from: Option<String>,
    #[serde(default)]
    pub release_notes: String,
    pub assets: HashMap<String, ManifestAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRelease {
    pub version: Version,
    pub published_at: String,
    pub release_notes: String,
    pub asset_key: String,
    pub asset: ManifestAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestEval {
    UpToDate,
    UpdateAvailable(VerifiedRelease),
}

pub fn asset_key_for_platform(os: &str, arch: &str, mode: InstallMode) -> Option<&'static str> {
    match (os, arch, mode) {
        ("windows", "x86_64", InstallMode::WindowsInstaller) => Some("windows-x86_64-installer"),
        ("windows", "x86_64", _) => Some("windows-x86_64-portable"),
        ("windows", "aarch64", InstallMode::WindowsInstaller) => Some("windows-arm64-installer"),
        ("windows", "aarch64", _) => Some("windows-arm64-portable"),
        ("linux", "x86_64", InstallMode::LinuxPackage) => Some("linux-x86_64-deb"),
        ("linux", "x86_64", _) => Some("linux-x86_64-tarball"),
        ("linux", "aarch64", InstallMode::LinuxPackage) => Some("linux-arm64-deb"),
        ("linux", "aarch64", _) => Some("linux-arm64-tarball"),
        ("macos", "aarch64", _) => Some("macos-arm64-dmg"),
        _ => None,
    }
}

pub fn parse_and_validate_manifest(
    raw_bytes: &[u8],
    current_version: &Version,
    expected_channel: UpdateChannel,
    os: &str,
    arch: &str,
    install_mode: InstallMode,
) -> Result<ManifestEval, String> {
    let manifest: UpdateManifest =
        serde_json::from_slice(raw_bytes).map_err(|e| format!("Malformed update manifest: {e}"))?;

    if manifest.schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported manifest schema version {}",
            manifest.schema_version
        ));
    }

    if manifest.channel != expected_channel {
        return Err("Manifest update channel does not match requested channel".to_string());
    }

    let candidate_ver = Version::parse(manifest.version.trim())
        .map_err(|e| format!("Invalid manifest semver '{}': {e}", manifest.version))?;

    if let Some(min_str) = &manifest.min_supported_from {
        let min_ver = Version::parse(min_str.trim())
            .map_err(|e| format!("Invalid min_supported_from version '{min_str}': {e}"))?;
        if current_version < &min_ver {
            return Err(format!(
                "Release v{} requires upgrading to at least v{} first.",
                candidate_ver, min_ver
            ));
        }
    }

    if candidate_ver < *current_version {
        return Err(format!(
            "Rejected downgrade from v{} to v{}",
            current_version, candidate_ver
        ));
    }

    if candidate_ver == *current_version {
        return Ok(ManifestEval::UpToDate);
    }

    let Some(asset_key) = asset_key_for_platform(os, arch, install_mode) else {
        return Err(format!("No update asset target for platform {os}/{arch}"));
    };

    let asset = manifest
        .assets
        .get(asset_key)
        .ok_or_else(|| format!("Manifest does not contain an asset for '{asset_key}'"))?
        .clone();

    if asset.size == 0 || asset.size > MAX_DOWNLOAD_BYTES {
        return Err(format!(
            "Asset '{asset_key}' size {} is outside safe limits",
            asset.size
        ));
    }

    let clean_sha = asset.sha256.trim();
    if clean_sha.len() != 64 || !clean_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Asset '{asset_key}' has invalid SHA-256 digest"));
    }

    validate_release_url(&asset.url, EndpointRole::Asset, false)?;

    Ok(ManifestEval::UpdateAvailable(VerifiedRelease {
        version: candidate_ver,
        published_at: manifest.published_at,
        release_notes: manifest.release_notes,
        asset_key: asset_key.to_string(),
        asset,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest_json(version: &str, schema: u32, channel: &str) -> Vec<u8> {
        let sha = "a".repeat(64);
        format!(
            r#"{{
              "schema_version": {schema},
              "channel": "{channel}",
              "version": "{version}",
              "published_at": "2026-12-15T00:00:00Z",
              "release_notes": "Stability fixes",
              "assets": {{
                "windows-x86_64-installer": {{
                  "url": "https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v{version}/BoomStudio-Setup-x86_64.exe",
                  "sha256": "{sha}",
                  "size": 1240000
                }},
                "windows-x86_64-portable": {{
                  "url": "https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v{version}/Boom-Studio-windows-x86_64.exe",
                  "sha256": "{sha}",
                  "size": 1240000
                }}
              }}
            }}"#
        )
        .into_bytes()
    }

    #[test]
    fn evaluates_semver_and_prerelease_ordering_and_rejects_downgrades() {
        let cur = Version::parse("0.2.0").unwrap();
        let cur_rc = Version::parse("0.2.0-rc.1").unwrap();

        // Newer patch -> UpdateAvailable
        let newer = sample_manifest_json("0.2.1", 1, "stable");
        match parse_and_validate_manifest(
            &newer,
            &cur,
            UpdateChannel::Stable,
            "windows",
            "x86_64",
            InstallMode::WindowsInstaller,
        )
        .unwrap()
        {
            ManifestEval::UpdateAvailable(rel) => assert_eq!(rel.version.to_string(), "0.2.1"),
            ManifestEval::UpToDate => panic!("expected update available"),
        }

        // Prerelease 0.2.0-rc.1 -> 0.2.0 is a valid upgrade under semver rules
        let release = sample_manifest_json("0.2.0", 1, "stable");
        assert!(matches!(
            parse_and_validate_manifest(
                &release,
                &cur_rc,
                UpdateChannel::Stable,
                "windows",
                "x86_64",
                InstallMode::WindowsPortable,
            )
            .unwrap(),
            ManifestEval::UpdateAvailable(_)
        ));

        // Same version -> UpToDate
        assert_eq!(
            parse_and_validate_manifest(
                &release,
                &cur,
                UpdateChannel::Stable,
                "windows",
                "x86_64",
                InstallMode::WindowsInstaller,
            )
            .unwrap(),
            ManifestEval::UpToDate
        );

        // Older version -> Explicit downgrade error (including 0.2.0-beta.1 < 0.2.0)
        let older = sample_manifest_json("0.1.9", 1, "stable");
        assert!(parse_and_validate_manifest(
            &older,
            &cur,
            UpdateChannel::Stable,
            "windows",
            "x86_64",
            InstallMode::WindowsInstaller,
        )
        .is_err());

        let pre_downgrade = sample_manifest_json("0.2.0-rc.2", 1, "stable");
        assert!(parse_and_validate_manifest(
            &pre_downgrade,
            &cur,
            UpdateChannel::Stable,
            "windows",
            "x86_64",
            InstallMode::WindowsInstaller,
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_schemas_wrong_channels_and_missing_platform_assets() {
        let cur = Version::parse("0.2.0").unwrap();

        let bad_schema = sample_manifest_json("0.2.1", 99, "stable");
        assert!(parse_and_validate_manifest(
            &bad_schema,
            &cur,
            UpdateChannel::Stable,
            "windows",
            "x86_64",
            InstallMode::WindowsInstaller,
        )
        .is_err());

        let wrong_channel = sample_manifest_json("0.2.1", 1, "beta");
        assert!(parse_and_validate_manifest(
            &wrong_channel,
            &cur,
            UpdateChannel::Stable,
            "windows",
            "x86_64",
            InstallMode::WindowsInstaller,
        )
        .is_err());

        let missing_platform = sample_manifest_json("0.2.1", 1, "stable");
        assert!(parse_and_validate_manifest(
            &missing_platform,
            &cur,
            UpdateChannel::Stable,
            "linux",
            "aarch64",
            InstallMode::LinuxPortableUser,
        )
        .is_err());
    }
}
