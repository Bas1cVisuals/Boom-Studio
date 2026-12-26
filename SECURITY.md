# Security Policy

## Reporting a Vulnerability
If you discover a security issue in **Bloom Live Wallpaper Studio** (for example, in the WebView IPC origin checks, thumbnail handler, or signed updater), please report it privately via **GitHub Security Advisories** on this repository instead of opening a public issue.

## Supported Versions
Only the latest tagged release (`v1.x`) receives security fixes and updates.

## Updater Verification
Bloom Studio's updater pipeline verifies **Ed25519 manifest signatures** and **SHA-256 asset checksums** before staging any downloaded release. Every GitHub Release also publishes a `SHA256SUMS.txt` file for manual verification.
