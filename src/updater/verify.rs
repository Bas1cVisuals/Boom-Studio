use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

/// Production release Ed25519 public verifying key (32-byte hex, 64 hex chars).
/// Keep `None` until the offline production release signing keypair is provisioned.
/// NEVER commit or store a private production signing key in this repository.
pub const PRODUCTION_PUBLIC_KEY_HEX: Option<&str> = None;

/// Approved production HTTPS endpoint for signed manifest and detached signature.
pub const PRODUCTION_MANIFEST_URL: Option<&str> = None;
pub const PRODUCTION_SIGNATURE_URL: Option<&str> = None;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredUpdateSource {
    pub manifest_url: String,
    pub signature_url: String,
    pub verifying_key: VerifyingKey,
}

pub fn configured_production_source() -> Result<ConfiguredUpdateSource, String> {
    let (Some(key_hex), Some(manifest_url), Some(sig_url)) = (
        PRODUCTION_PUBLIC_KEY_HEX,
        PRODUCTION_MANIFEST_URL,
        PRODUCTION_SIGNATURE_URL,
    ) else {
        return Err(
            "Updates are not configured yet (no production signing key or manifest endpoint is set for this build)."
                .to_string(),
        );
    };

    let verifying_key = parse_verifying_key_hex(key_hex)?;
    Ok(ConfiguredUpdateSource {
        manifest_url: manifest_url.to_string(),
        signature_url: sig_url.to_string(),
        verifying_key,
    })
}

pub fn parse_hex_bytes(hex: &str) -> Result<Vec<u8>, String> {
    let clean = hex.trim();
    if !clean.len().is_multiple_of(2) || clean.is_empty() {
        return Err("Invalid hexadecimal string length".to_string());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).map_err(|_| "Invalid UTF-8 in hex".to_string())?;
        let val = u8::from_str_radix(s, 16).map_err(|_| "Invalid hex digit".to_string())?;
        out.push(val);
    }
    Ok(out)
}

pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

pub fn parse_verifying_key_hex(hex: &str) -> Result<VerifyingKey, String> {
    let raw = parse_hex_bytes(hex)?;
    let arr: [u8; 32] = raw
        .try_into()
        .map_err(|_| "Ed25519 verifying key must be exactly 32 bytes".to_string())?;
    VerifyingKey::from_bytes(&arr).map_err(|e| format!("Invalid Ed25519 verifying key: {e}"))
}

pub fn parse_signature_bytes(raw: &[u8]) -> Result<Signature, String> {
    if raw.len() == 64 {
        let arr: [u8; 64] = raw.try_into().map_err(|_| "Signature length error")?;
        return Ok(Signature::from_bytes(&arr));
    }
    if let Ok(text) = std::str::from_utf8(raw) {
        let trimmed = text.trim();
        if trimmed.len() == 128 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            let decoded = parse_hex_bytes(trimmed)?;
            let arr: [u8; 64] = decoded
                .try_into()
                .map_err(|_| "Hex signature must be 64 bytes".to_string())?;
            return Ok(Signature::from_bytes(&arr));
        }
    }
    Err("Signature must be 64 raw bytes or a 128-character hex string".to_string())
}

pub fn verify_manifest_signature(
    raw_manifest_bytes: &[u8],
    signature_bytes: &[u8],
    key: &VerifyingKey,
) -> Result<(), String> {
    let sig = parse_signature_bytes(signature_bytes)?;
    key.verify(raw_manifest_bytes, &sig)
        .map_err(|_| "Manifest Ed25519 signature verification failed".to_string())
}

pub fn verify_file_sha256_and_size(
    path: &Path,
    expected_sha256_hex: &str,
    expected_size: u64,
) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot inspect staged file: {e}"))?;
    if meta.len() != expected_size {
        return Err(format!(
            "Downloaded size mismatch (expected {} bytes, got {} bytes)",
            expected_size,
            meta.len()
        ));
    }

    let expected_norm = expected_sha256_hex.trim().to_ascii_lowercase();
    if expected_norm.len() != 64 || !expected_norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Manifest SHA-256 checksum format is invalid".to_string());
    }

    let file = File::open(path).map_err(|e| format!("Failed to open file for SHA-256: {e}"))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Error hashing downloaded file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual_hex = encode_hex_lower(&hasher.finalize());
    if actual_hex != expected_norm {
        return Err("Downloaded file SHA-256 verification failed".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn test_signing_key() -> SigningKey {
        // Deterministic test-only seed; never used for production releases.
        SigningKey::from_bytes(&[
            0x4a, 0x71, 0x19, 0x82, 0xc3, 0x05, 0xe8, 0x2f, 0x11, 0x9b, 0x44, 0x6c, 0xa2, 0x55,
            0x09, 0xd4, 0x3b, 0x7e, 0x90, 0x12, 0x67, 0x8a, 0xf1, 0x22, 0x58, 0x43, 0xbc, 0xde,
            0x01, 0x34, 0x79, 0xaa,
        ])
    }

    #[test]
    fn verifies_valid_and_rejects_tampered_or_wrong_key_signatures() {
        let sk = test_signing_key();
        let vk = sk.verifying_key();
        let raw_manifest = br#"{"schema_version":1,"channel":"stable","version":"0.2.1"}"#;
        let sig = sk.sign(raw_manifest);

        assert!(verify_manifest_signature(raw_manifest, &sig.to_bytes(), &vk).is_ok());

        let hex_sig = encode_hex_lower(&sig.to_bytes());
        assert!(verify_manifest_signature(raw_manifest, hex_sig.as_bytes(), &vk).is_ok());

        let mut tampered = raw_manifest.to_vec();
        tampered[20] ^= 0x01;
        assert!(verify_manifest_signature(&tampered, &sig.to_bytes(), &vk).is_err());

        let wrong_vk = SigningKey::from_bytes(&[0x99u8; 32]).verifying_key();
        assert!(verify_manifest_signature(raw_manifest, &sig.to_bytes(), &wrong_vk).is_err());
    }

    #[test]
    fn unconfigured_production_source_reports_explicitly_without_faking_success() {
        assert!(PRODUCTION_PUBLIC_KEY_HEX.is_none());
        let res = configured_production_source();
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("not configured"));
    }

    #[test]
    fn verifies_sha256_and_exact_size_and_rejects_mismatches() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aurapaper_verify_{now}"));
        std::fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("payload.bin");
        let content = b"aurapaper-verified-binary-payload";
        std::fs::write(&file_path, content).unwrap();

        let digest = encode_hex_lower(&Sha256::digest(content));
        assert!(verify_file_sha256_and_size(&file_path, &digest, content.len() as u64).is_ok());
        assert!(
            verify_file_sha256_and_size(&file_path, &digest, (content.len() + 1) as u64).is_err()
        );
        assert!(
            verify_file_sha256_and_size(&file_path, &"0".repeat(64), content.len() as u64).is_err()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
