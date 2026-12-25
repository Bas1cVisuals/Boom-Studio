use crate::updater::verify::verify_file_sha256_and_size;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::{Agent, AgentBuilder, Resolver, Response};

pub const MAX_MANIFEST_BYTES: u64 = 512 * 1024;
pub const MAX_DOWNLOAD_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_REDIRECTS: usize = 5;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);

const REPO_RELEASE_PREFIX: &str = "/Bas1cVisuals/AuraPaper/releases/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointRole {
    Manifest,
    Asset,
}

pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped_v4) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped_v4);
            }
            if v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
            {
                return false;
            }
            // Reject documentation prefix 2001:db8::/32
            let segs = v6.segments();
            if segs[0] == 0x2001 && segs[1] == 0x0db8 {
                return false;
            }
            true
        }
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let oct = ip.octets();
    if ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
    {
        return false;
    }
    // 0.0.0.0/8 ("this network")
    if oct[0] == 0 {
        return false;
    }
    // 100.64.0.0/10 (Carrier-Grade NAT RFC 6598)
    if oct[0] == 100 && (oct[1] & 0b1100_0000) == 64 {
        return false;
    }
    // 192.0.0.0/24 (IETF protocol assignments)
    if oct[0] == 192 && oct[1] == 0 && oct[2] == 0 {
        return false;
    }
    // 198.18.0.0/15 (Benchmarking)
    if oct[0] == 198 && (oct[1] == 18 || oct[1] == 19) {
        return false;
    }
    // 240.0.0.0/4 (Reserved future use)
    if oct[0] >= 240 {
        return false;
    }
    true
}

pub fn validate_release_url(
    raw_url: &str,
    role: EndpointRole,
    is_redirect: bool,
) -> Result<(), String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Update URL contains invalid characters".to_string());
    }

    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err("Update URLs must strictly use HTTPS".to_string());
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    if authority.is_empty() || authority.contains('@') {
        return Err("Update URL authority is invalid".to_string());
    }

    let (host, port_opt) = if authority.starts_with('[') {
        return Err("Literal IPv6 hosts are not permitted for updates".to_string());
    } else if let Some((h, p)) = authority.split_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };

    if let Some(port) = port_opt {
        if port != "443" {
            return Err(format!("Unsupported HTTPS port '{port}' in update URL"));
        }
    }

    if host.parse::<IpAddr>().is_ok() {
        return Err("Literal IP destinations are not permitted for updates".to_string());
    }

    let host_lower = host.to_ascii_lowercase();
    let path_only = path_and_query.split(['?', '#']).next().unwrap_or("/");

    if host_lower == "github.com" {
        if !path_only.starts_with(REPO_RELEASE_PREFIX) {
            return Err("GitHub URL does not point to AuraPaper releases".to_string());
        }
        return Ok(());
    }

    let is_github_cdn = host_lower == "objects.githubusercontent.com"
        || host_lower == "release-assets.githubusercontent.com"
        || host_lower == "github-releases.githubusercontent.com";

    if is_redirect && is_github_cdn && matches!(role, EndpointRole::Asset | EndpointRole::Manifest)
    {
        return Ok(());
    }

    Err(format!(
        "Disallowed update destination host '{}'",
        host_lower
    ))
}

pub fn resolve_redirect_url(
    current_url: &str,
    location: &str,
    role: EndpointRole,
) -> Result<String, String> {
    let loc = location.trim();
    let candidate = if loc.starts_with('/') {
        let rest = current_url
            .strip_prefix("https://")
            .ok_or_else(|| "Current URL is not HTTPS".to_string())?;
        let authority = rest.split('/').next().unwrap_or("");
        format!("https://{authority}{loc}")
    } else {
        loc.to_string()
    };

    validate_release_url(&candidate, role, true)?;
    Ok(candidate)
}

#[derive(Debug)]
struct SafePublicResolver;

impl Resolver for SafePublicResolver {
    fn resolve(&self, netloc: &str) -> io::Result<Vec<SocketAddr>> {
        let addrs: Vec<SocketAddr> = netloc.to_socket_addrs()?.collect();
        if addrs.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "DNS lookup returned no addresses",
            ));
        }
        for addr in &addrs {
            if !is_public_routable_ip(addr.ip()) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("Rejected non-public IP destination {}", addr.ip()),
                ));
            }
        }
        Ok(addrs)
    }
}

fn build_agent() -> Agent {
    AgentBuilder::new()
        .redirects(0)
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(READ_TIMEOUT)
        .resolver(SafePublicResolver)
        .build()
}

fn get_following_validated_redirects(url: &str, role: EndpointRole) -> Result<Response, String> {
    validate_release_url(url, role, false)?;
    let agent = build_agent();
    let mut current = url.to_string();

    for hop in 0..=MAX_REDIRECTS {
        let resp = agent
            .get(&current)
            .set(
                "User-Agent",
                concat!("AuraPaper/", env!("CARGO_PKG_VERSION")),
            )
            .call()
            .map_err(|e| format!("Network request failed: {e}"))?;

        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return Err("Too many HTTP redirects while fetching update".to_string());
            }
            let location = resp
                .header("Location")
                .ok_or_else(|| "Redirect response missing Location header".to_string())?;
            current = resolve_redirect_url(&current, location, role)?;
            continue;
        }

        if !(200..300).contains(&status) {
            return Err(format!("Update server returned HTTP {status}"));
        }
        return Ok(resp);
    }

    Err("Exceeded maximum redirect hops".to_string())
}

pub fn fetch_small_bytes(url: &str, role: EndpointRole, max_bytes: u64) -> Result<Vec<u8>, String> {
    let resp = get_following_validated_redirects(url, role)?;
    let mut reader = resp.into_reader().take(max_bytes.saturating_add(1));
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed to read update metadata: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err("Update metadata exceeded maximum allowed size".to_string());
    }
    Ok(buf)
}

pub fn stream_to_verified_file<R: Read, F: FnMut(u64, u64)>(
    mut reader: R,
    part_path: &Path,
    verified_path: &Path,
    expected_sha256: &str,
    expected_size: u64,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String> {
    if expected_size == 0 || expected_size > MAX_DOWNLOAD_BYTES {
        return Err("Update file size exceeds safety limit".to_string());
    }
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create staging dir: {e}"))?;
    }
    let _ = fs::remove_file(part_path);

    let write_res = (|| -> Result<(), String> {
        let mut out =
            File::create(part_path).map_err(|e| format!("Cannot create staging file: {e}"))?;
        let mut buf = [0u8; 16 * 1024];
        let mut received = 0u64;
        let mut last_reported = 0u64;

        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Download read error: {e}"))?;
            if n == 0 {
                break;
            }
            received = received
                .checked_add(n as u64)
                .ok_or_else(|| "Download byte count overflow".to_string())?;
            if received > expected_size {
                return Err("Download exceeded expected file size".to_string());
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Failed writing update file: {e}"))?;

            if received == expected_size || received.saturating_sub(last_reported) >= 64 * 1024 {
                last_reported = received;
                on_progress(received, expected_size);
            }
        }

        out.flush()
            .map_err(|e| format!("Failed flushing download: {e}"))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(part_path);
        return Err(err);
    }

    if let Err(err) = verify_file_sha256_and_size(part_path, expected_sha256, expected_size) {
        let _ = fs::remove_file(part_path);
        return Err(err);
    }

    if verified_path.exists() {
        let _ = fs::remove_file(verified_path);
    }
    fs::rename(part_path, verified_path).map_err(|e| {
        let _ = fs::remove_file(part_path);
        format!("Failed promoting verified download: {e}")
    })?;

    Ok(verified_path.to_path_buf())
}

pub fn download_and_verify_asset<F: FnMut(u64, u64)>(
    url: &str,
    staging_dir: &Path,
    file_name: &str,
    expected_sha256: &str,
    expected_size: u64,
    cancel_flag: &AtomicBool,
    on_progress: F,
) -> Result<PathBuf, String> {
    let resp = get_following_validated_redirects(url, EndpointRole::Asset)?;
    let safe_name = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("aurapaper-update.bin");
    let part_path = staging_dir.join(format!("{safe_name}.part"));
    let verified_path = staging_dir.join(safe_name);

    stream_to_verified_file(
        resp.into_reader(),
        &part_path,
        &verified_path,
        expected_sha256,
        expected_size,
        cancel_flag,
        on_progress,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::verify::encode_hex_lower;
    use sha2::{Digest, Sha256};

    #[test]
    fn rejects_non_https_disallowed_hosts_literal_ips_and_bad_redirects() {
        assert!(validate_release_url(
            "https://github.com/Bas1cVisuals/AuraPaper/releases/latest/download/latest.json",
            EndpointRole::Manifest,
            false
        )
        .is_ok());

        // Must be HTTPS
        assert!(validate_release_url(
            "http://github.com/Bas1cVisuals/AuraPaper/releases/latest/download/latest.json",
            EndpointRole::Manifest,
            false
        )
        .is_err());

        // Wrong repo/path on GitHub
        assert!(validate_release_url(
            "https://github.com/evil/other-repo/releases/download/v1.0.0/payload.exe",
            EndpointRole::Asset,
            false
        )
        .is_err());

        // Disallowed host / userinfo / custom port / literal IP
        assert!(
            validate_release_url("https://evil.example.com/a.exe", EndpointRole::Asset, true)
                .is_err()
        );
        assert!(validate_release_url(
            "https://github.com@evil.com/Bas1cVisuals/AuraPaper/releases/",
            EndpointRole::Manifest,
            false
        )
        .is_err());
        assert!(validate_release_url(
            "https://github.com:8443/Bas1cVisuals/AuraPaper/releases/",
            EndpointRole::Manifest,
            false
        )
        .is_err());
        assert!(
            validate_release_url("https://127.0.0.1/payload.exe", EndpointRole::Asset, true)
                .is_err()
        );
        assert!(
            validate_release_url("https://[::1]/payload.exe", EndpointRole::Asset, true).is_err()
        );

        // Approved GitHub CDN redirect is allowed; downgrade or arbitrary CDN redirect is blocked
        let init = "https://github.com/Bas1cVisuals/AuraPaper/releases/download/v0.2.1/app.exe";
        assert!(resolve_redirect_url(
            init,
            "https://objects.githubusercontent.com/github-production-release-asset-123/app.exe",
            EndpointRole::Asset
        )
        .is_ok());
        assert!(
            resolve_redirect_url(init, "https://attacker.com/app.exe", EndpointRole::Asset)
                .is_err()
        );
        assert!(resolve_redirect_url(
            init,
            "http://objects.githubusercontent.com/app.exe",
            EndpointRole::Asset
        )
        .is_err());
    }

    #[test]
    fn rejects_private_loopback_link_local_cgnat_and_mapped_ips() {
        assert!(is_public_routable_ip("140.82.112.4".parse().unwrap()));
        assert!(is_public_routable_ip("2606:4700::1111".parse().unwrap()));

        let blocked = [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.10",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.10",
            "::ffff:169.254.169.254",
        ];
        for s in blocked {
            let ip: IpAddr = s.parse().unwrap();
            assert!(!is_public_routable_ip(ip), "expected {s} to be rejected");
        }
    }

    #[test]
    fn streaming_download_cleans_part_files_on_hash_mismatch_size_mismatch_and_cancel() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aurapaper_dl_{now}"));
        fs::create_dir_all(&dir).unwrap();

        let payload = vec![0x42u8; 32_768];
        let good_sha = encode_hex_lower(&Sha256::digest(&payload));

        // 1. Valid stream promotes cleanly and removes .part
        let part = dir.join("ok.bin.part");
        let verified = dir.join("ok.bin");
        let cancel = AtomicBool::new(false);
        let mut ticks = 0usize;
        let out = stream_to_verified_file(
            &payload[..],
            &part,
            &verified,
            &good_sha,
            payload.len() as u64,
            &cancel,
            |_, _| ticks += 1,
        )
        .expect("valid download should succeed");
        assert_eq!(out, verified);
        assert!(verified.exists());
        assert!(!part.exists());
        assert!(ticks >= 1);

        // 2. Hash mismatch deletes .part and does not promote
        let bad_part = dir.join("badhash.bin.part");
        let bad_verified = dir.join("badhash.bin");
        let err = stream_to_verified_file(
            &payload[..],
            &bad_part,
            &bad_verified,
            &"f".repeat(64),
            payload.len() as u64,
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        assert!(err.contains("SHA-256"));
        assert!(!bad_part.exists());
        assert!(!bad_verified.exists());

        // 3. Size mismatch deletes .part
        let size_part = dir.join("badsize.bin.part");
        let size_verified = dir.join("badsize.bin");
        assert!(stream_to_verified_file(
            &payload[..],
            &size_part,
            &size_verified,
            &good_sha,
            (payload.len() + 100) as u64,
            &cancel,
            |_, _| {},
        )
        .is_err());
        assert!(!size_part.exists());
        assert!(!size_verified.exists());

        // 4. Cancellation removes partial file cleanly
        let c_part = dir.join("cancel.bin.part");
        let c_verified = dir.join("cancel.bin");
        let cancel_now = AtomicBool::new(true);
        let c_err = stream_to_verified_file(
            &payload[..],
            &c_part,
            &c_verified,
            &good_sha,
            payload.len() as u64,
            &cancel_now,
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(c_err, "cancelled");
        assert!(!c_part.exists());
        assert!(!c_verified.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
