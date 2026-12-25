<p align="center">
  <img src=".github/assets/banner.svg" alt="Boom Live Wallpaper Studio Banner" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/Bas1cVisuals/Boom-Studio/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/Bas1cVisuals/Boom-Studio/ci.yml?branch=main&style=for-the-badge&label=CI&color=27272a&labelColor=09090b" alt="CI Status" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-f4f4f5?style=for-the-badge&labelColor=09090b" alt="MIT License" />
  </a>
  <img src="https://img.shields.io/badge/Rust-1.8%20MB-e4e4e7?style=for-the-badge&labelColor=09090b" alt="Rust Native 1.8 MB" />
  <img src="https://img.shields.io/badge/Arch-x86__64%20%7C%20ARM64-a1a1aa?style=for-the-badge&labelColor=09090b" alt="Architectures" />
</p>

<p align="center">
  <strong>A fast, reliable, ultra-lightweight multi-monitor live &amp; static wallpaper engine.</strong><br/>
  Pure Rust with DirectComposition hardware playback, a Minimal Studio + Visual Desk UI, and zero persistent WebView bloat.
</p>

---

## Features

- **Minimal Studio + Visual Desk UI** — Slim monochrome sidebar, proportional live-preview monitor bezels (`Library` & `Screens` views), borderless `16:9` gallery, and smooth GPU-only `transform`/`opacity` animations (`prefers-reduced-motion` supported).
- **Zero Background UI Bloat** — Window hides instantaneously on close and destroys the WebView2 instance, keeping only the native playback & tray engine running.
- **Flash-Free Launch** — Window stays hidden until WebView2 paints its first state frame, matching your Dark/Light canvas color with zero flicker.
- **Wide-Codec Media Previews** — 3-tier `480×270` atomic JPEG thumbnail pipeline:
  1. **Windows Media Foundation** with video processing & hardware transforms (H.264, HEVC/H.265, VP8/VP9, AV1, WMV, MOV, WebM).
  2. **Pure-Rust `NV12` → `RGBA`** software conversion fallback.
  3. **Optional system `ffmpeg` fallback** on `PATH` (never bundled) for MKV, ProRes, 10-bit codecs, FLV, and animated WebP/GIF.
- **Smart Auto-Pause & Gamer Shortcuts** — Auto-pause on fullscreen apps/games, battery/Energy Saver, session lock, and sleep/wake.
  - **`Space`** — Pause / Resume
  - **`M`** — Mute / Unmute
  - **`G`** — Eco 30 FPS cap
  - **`Ctrl+F`** — Search
- **Smart Memory Trimming** — Automatically trims working set memory after thumbnail generation, wallpaper switching, removals, stopping live playback, and closing to the tray.
- **Redesigned Settings** — Clean grouped cards (`Appearance`, `Performance & Power`, `Displays & Startup`, `Updates`) with custom pill toggle switches.
- **Signed Updater Architecture** — Built-in Ed25519 manifest signature + SHA-256 asset verification ready for production release keys.

---

## Build from Source

### Windows (`x64` & `ARM64`)
Requires the Rust toolchain, MSVC Build Tools, and Windows 10/11 SDK:

```powershell
# Build x64 release
.\build.ps1 -Arch x64

# Cross-compile ARM64
rustup target add aarch64-pc-windows-msvc
.\build.ps1 -Arch arm64
```

### Linux (`x86_64` & `ARM64`)
```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev
cargo build --release
```

### macOS (`ARM64`)
```bash
cargo build --release
```

---

## License

Released under the [MIT License](LICENSE).
