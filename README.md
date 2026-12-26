<p align="center">
  <img src=".github/assets/banner.svg" alt="Bloom Live Wallpaper Studio Banner" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/Bas1cVisuals/Bloom-Studio/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/Bas1cVisuals/Bloom-Studio/ci.yml?branch=main&style=for-the-badge&label=CI&color=22c55e&labelColor=18181b" alt="CI Status" />
  </a>
  <a href="https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest">
    <img src="https://img.shields.io/github/v/release/Bas1cVisuals/Bloom-Studio?style=for-the-badge&label=Release&color=e4e4e7&labelColor=18181b" alt="Latest Release" />
  </a>
  <a href="https://github.com/Bas1cVisuals/Bloom-Studio/releases">
    <img src="https://img.shields.io/github/downloads/Bas1cVisuals/Bloom-Studio/total?style=for-the-badge&label=Downloads&color=d4d4d8&labelColor=18181b" alt="Total Downloads" />
  </a>
  <a href="https://github.com/Bas1cVisuals/Bloom-Studio/stargazers">
    <img src="https://img.shields.io/github/stars/Bas1cVisuals/Bloom-Studio?style=for-the-badge&label=Stars&color=f4f4f5&labelColor=18181b" alt="GitHub Stars" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/Bas1cVisuals/Bloom-Studio?style=for-the-badge&label=License&color=f4f4f5&labelColor=18181b" alt="License" />
  </a>
</p>

<p align="center">
  <strong>Your desktop, in bloom.</strong><br/>
  A fast, calm, multi-monitor live &amp; static wallpaper engine powered by a <strong>~1.87 MB native Rust engine</strong> and an <strong>on-demand WebView2 Bento Studio UI</strong> that unloads completely when closed to the system tray.
</p>

<p align="center">
  <a href="#download--install"><strong>Download</strong></a> ·
  <a href="#features"><strong>Features</strong></a> ·
  <a href="#how-it-works"><strong>Architecture</strong></a> ·
  <a href="#roadmap"><strong>Roadmap</strong></a> ·
  <a href="https://github.com/Bas1cVisuals/Bloom-Studio/discussions"><strong>Discussions</strong></a>
</p>

---

## Preview

<p align="center">
  <img src=".github/assets/preview.jpg" alt="Bloom Live Wallpaper Studio — Bento Dashboard Preview" width="100%" />
</p>
<p align="center">
  <sub>Bento Studio Dashboard — Adaptive Glow, Now Playing hero, stacked Displays with drag-to-assign, and borderless Collection shelf.</sub>
</p>

---

## Download & Install

No coding or build tools required — grab the latest installer for your device from [**Releases**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest):

| Platform | Architecture | Recommended Installer | Portable Binary |
| :--- | :--- | :--- | :--- |
| **Windows 10 / 11** | `x86_64` *(Most PCs)* | [**`BloomStudio-Setup-x86_64.exe`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BloomStudio-Setup-x86_64.exe) | [`Bloom-Studio-windows-x86_64.exe`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/Bloom-Studio-windows-x86_64.exe) |
| **Windows 11 on ARM** | `ARM64` *(Snapdragon X)* | [**`BloomStudio-Setup-arm64.exe`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BloomStudio-Setup-arm64.exe) | [`Bloom-Studio-windows-arm64.exe`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/Bloom-Studio-windows-arm64.exe) |
| **Ubuntu / Debian** | `x86_64` | [**`boom-studio_2.1.0_amd64.deb`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v2.1.0/boom-studio_2.1.0_amd64.deb) | [`boom-studio-linux-x86_64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-linux-x86_64.tar.gz) |
| **Linux ARM64 / Raspberry Pi** | `ARM64` | [**`boom-studio_2.1.0_arm64.deb`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v2.1.0/boom-studio_2.1.0_arm64.deb) | [`boom-studio-linux-arm64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-linux-arm64.tar.gz) |
| **macOS** | `ARM64` *(Apple Silicon)* | [**`BoomStudio-macOS-arm64.dmg`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BoomStudio-macOS-arm64.dmg) | [`boom-studio-macos-arm64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-macos-arm64.tar.gz) |

> **Windows SmartScreen:** New unsigned indie releases may show *"Windows protected your PC"* — click **More info → Run anyway**.
>
> **Verify downloads:** Every release publishes `SHA256SUMS.txt`. Check on Windows with:
> ```powershell
> Get-FileHash .\BloomStudio-Setup-x86_64.exe -Algorithm SHA256
> ```

---

## Why Choose Bloom Studio?

Most desktop wallpaper engines bundle an entire browser (`150–400 MB`), keep heavy UI processes running 24/7, or eat GPU headroom while you work and game. **Bloom Studio** is engineered to stay invisible when closed and effortless when open.

| What Matters | Typical Heavy Wallpaper Apps | Bloom Live Wallpaper Studio |
| :--- | :--- | :--- |
| **Binary / Download Size** | 100 – 400+ MB (bundled browser) | **~1.87 MB** native Rust executable |
| **UI RAM While in Tray** | Persistent browser process 24/7 | **Destroyed on close** + auto `trim_memory()` |
| **Multi-Monitor Video Sync** | 1 decoder per monitor | **1 shared decoder** across synced displays |
| **Static Wallpapers** | Often keeps render loop alive | **0% GPU**, zero idle timers |
| **Multi-Monitor Controls** | Nested dropdown menus | **Bento Display Cards + Drag-to-Display** |
| **Video Preview Codecs** | Fails silently on uncommon codecs | **3-tier pipeline** (MF + NV12 + optional `ffmpeg`) |
| **Open / Close Latency** | White/black blank flash | **Flash-free reveal** & instant hide-on-close |
| **Release Integrity** | Plain unsigned downloads | **`SHA256SUMS.txt`** + Ed25519 updater architecture |

---

## Features

### Bento Studio Dashboard & Adaptive Glow
- **Minimal Top Bar (No Sidebar)** — Sculpted Ceramic Bloom icon, pulsing live status dot, 1-click **Eco** toggle, Black/White theme switch, Settings, and **`+ Add Media`**.
- **Now Playing Hero Tile** — Full-bleed rounded preview with frosted glass **`Pause` / `Mute` / `Stop`**, **`Fill / Fit / Stretch`**, volume slider, and **`Synced · 1 Shared Decoder`** indicator.
- **Drag-to-Display Multi-Monitor Control** — Click or **drag any wallpaper card straight onto Display 1 or Display 2** to assign it instantly, or toggle **Sync All**.
- **Adaptive Ambient Glow** — Zero-bloat `8×8` `<canvas>` sampler smoothly tints the studio backlight behind the frosted Bento cards to match your active wallpaper over pure **Black (`#09090b`)** or **White (`#fafafa`)**.
- **Refined Settings** — Clean grouped cards (`Appearance`, `Performance & Power`, `Displays & Startup`, `Updates`) with custom pill toggle switches.

### Native Performance & Gamer Discipline
- **Single-Decode Shared Multi-Monitor Engine** — Synced displays share **1 `ID3D11Device`**, **1 `IMFDXGIDeviceManager`**, and **1 `IMFMediaEngine` decoder** for frame-locked playback and lower VRAM/GPU/RAM usage.
- **Smart Auto-Pause** — Pauses live playback automatically when a **fullscreen app or game** is active, on **battery / Energy Saver**, on **session lock (`Win+L`)**, or during **sleep/suspend**.
- **Silent Mute & Eco Mode** — Forces effective volume to `0.0` when muted; optional **30 FPS Eco cap** halves composition wakeups on laptops.
- **Automatic Memory Trimming** — Runs `trim_memory()` after thumbnail extraction, wallpaper switches, removals, **Stop**, and closing to the tray.
- **Bulletproof Recovery** — Handles Explorer restarts (`TaskbarCreated`), display hot-plugs, sleep/wake transitions, missing drives (with 1-click **Relocate**), and corrupt configs (automatic backup).

### Wide-Codec Media Previews (Zero Bloat)
Generates crisp `480×270` cached JPEG previews atomically using a 3-tier chain:
1. **Windows Media Foundation** with `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` & `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS` (H.264, HEVC/H.265, VP8/VP9, AV1, WMV, MOV, WebM).
2. **Pure-Rust `NV12` → `RGBA`** software conversion fallback.
3. **Optional system `ffmpeg` fallback** (if installed on `PATH` — never bundled) for MKV, ProRes, 10-bit codecs, FLV, and animated WebP/GIF.

### Keyboard Shortcuts
| Shortcut | Action |
| :--- | :--- |
| **`Space`** | Pause / Resume live wallpaper |
| **`M`** | Mute / Unmute audio |
| **`G`** | Toggle Eco (30 FPS) mode |
| **`Ctrl+F`** / **`⌘F`** | Focus search |
| **`Esc`** | Close Settings / clear search |

---

## How It Works

Bloom splits work into **two clean layers** so you get native speed *and* a modern desktop interface:

```mermaid
flowchart LR
    subgraph Engine ["Always-On Native Rust Engine (~1.87 MB)"]
        MF["Media Foundation + D3D11 + DirectComposition"]
        Tray["System Tray, Hot-Plug & Auto-Pause Watcher"]
        Thumb["3-Tier Wide-Codec Thumbnail Pipeline"]
        Upd["Signed Ed25519 / SHA-256 Updater"]
    end

    subgraph UI ["On-Demand Studio UI (Closed = Destroyed)"]
        WV["OS WebView2 (via wry) — Bento HTML / CSS / JS"]
    end

    WV <-->|"Strict origin-checked IPC"| Engine
```

- **Engine (100% Rust):** Always handles live video decoding (Direct3D 11 + DirectComposition + Media Foundation, supporting classic `WorkerW` and **Windows 11 24H2+ `Progman`** layering), static wallpapers, auto-pause watchers, thumbnails, and the system tray.
- **Studio UI (On-Demand OS WebView2 via `wry`):** Uses the WebView2 runtime built into Windows (no Electron, no bundled browser). **Created only when opened; destroyed immediately on close** with `Cache-Control: no-store` so upgrades always display the latest UI & icon.

---

## Platform Support

| Feature | Windows (`x64` / `ARM64`) | Linux (`x64` / `ARM64`) | macOS (`ARM64`) |
| :--- | :---: | :---: | :---: |
| **Static Wallpapers** (`PNG`, `JPG`, `WebP`, `BMP`) | Native `IDesktopWallpaper` | `gsettings`, `plasma`, `swww`, `swaybg`, `feh` | Native `osascript` |
| **Live Video** (`MP4`, `WebM`, `MKV`, `MOV`, `WMV`, `AVI`) | D3D11 + DirectComposition + MF | `mpvpaper` (Wayland) / `mpv` (X11) | Planned |
| **Shared Multi-Monitor Sync & Drag-to-Display** | Yes | Display-wide | Display-wide |
| **Auto-Pause on Battery** | `GetSystemPowerStatus` | `/sys/class/power_supply` | `pmset -g batt` |
| **Auto-Pause on Fullscreen / Lock** | Native Win32 + WTS | — | — |
| **System Tray & Autostart** | `Shell_NotifyIconW` + Registry | XDG `.desktop` autostart | — |

---

## How Boom Became Bloom

**Bloom Live Wallpaper Studio** didn't start with a marketing deck — it started with frustration over heavy desktop wallpaper apps keeping a full browser in RAM while you worked or gamed.

1. **The Early Spark (`Aura Paper`):** Proved native Rust + Direct3D 11 + DirectComposition + Media Foundation live wallpapers could run with an on-demand UI that unloads on close.
2. **The Performance Push (`Boom Studio` — `v1.0` to `v1.1`):** Separated into a clean standalone project with 3-tier wide-codec previews, flash-free launch / instant close, auto `trim_memory()`, real installers, and the **Single-Decode Shared Multi-Monitor Engine**.
3. **Finding the Soul (`Bloom Studio` — `v2.0` to `v2.1`):** Evolved from *Boom* to **Bloom** — evoking light, depth, and calm motion — paired with the **Sculpted Ceramic Bloom icon**, **Adaptive Glow** over Black & White, and the **Bento Studio Dashboard** with **drag-to-display** multi-monitor control.

---

## Roadmap

### Shipped (`v2.1.0`)
- [x] Native Rust engine (`~1.87 MB`) with Direct3D 11 + DirectComposition + Media Foundation
- [x] Single-decode shared multi-monitor sync (`Sync All`)
- [x] Bento Studio Dashboard + Adaptive Glow (Black & White themes) + Ceramic Bloom icon
- [x] Drag-to-display multi-monitor assignment
- [x] 3-tier wide-codec `480×270` thumbnail previews
- [x] Flash-free open, instant hide-on-close, and automatic `trim_memory()`
- [x] Cross-platform CI (`windows`, `linux-x64`, `linux-arm64`, `macos-arm64`) with `rust-cache` & `SHA256SUMS.txt`

### Planned Next
- [ ] **Event-driven per-monitor fullscreen pause** (`SetWinEventHook`) for instant Game Mode response
- [ ] **Scenes / Profiles** (1-click switching between *Focus*, *Gaming*, *Night* from UI & tray)
- [ ] **Playlists & time-of-day switching** (auto-follow Windows Light/Dark mode)
- [ ] **Optional native HLSL ambient & audio-reactive shaders** inside D3D11 (zero extra runtime)
- [ ] **Code signing & production Ed25519 auto-update key** (eliminate SmartScreen prompt)
- [ ] **Live app screenshot & benchmark table** (vs Wallpaper Engine / Lively)

---

## Build from Source

### Windows (`x64` & `ARM64`)
Requires [Rust](https://rustup.rs/) and **Visual Studio Build Tools** (*Desktop development with C++*):

```powershell
git clone https://github.com/Bas1cVisuals/Bloom-Studio.git
cd Bloom-Studio

# Build x64 release
.\build.ps1 -Arch x64

# Cross-compile ARM64
rustup target add aarch64-pc-windows-msvc
.\build.ps1 -Arch arm64
```

### Linux (`x86_64` & `ARM64`)
```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev
# Optional for live video & thumbnails:
# sudo apt-get install -y mpv wlr-randr swaybg ffmpegthumbnailer

cargo build --release
```

### macOS (`ARM64`)
```bash
cargo build --release
```

---

## Contributing & Security

- **Like Bloom Studio?** Consider giving it a **Star** — it helps others discover a lightweight native alternative.
- **Want to contribute?** Read [CONTRIBUTING.md](CONTRIBUTING.md) to get set up in minutes.
- **Found a bug or codec issue?** Open a structured [Bug Report](https://github.com/Bas1cVisuals/Bloom-Studio/issues/new?template=bug_report.yml).
- **Have an idea?** Share a [Feature Request](https://github.com/Bas1cVisuals/Bloom-Studio/issues/new?template=feature_request.yml) or join [Discussions](https://github.com/Bas1cVisuals/Bloom-Studio/discussions).
- **Security issue?** Please follow [SECURITY.md](SECURITY.md) for private reporting.

---

## Quick FAQ

- **Does Bloom Studio use Electron?** No. It is a native Rust binary (`~1.87 MB`). It uses the OS's built-in WebView2 only while the Studio window is open and destroys it when closed to the tray.
- **Why does memory look higher while a 4K live video plays?** A single uncompressed 4K frame is ~33 MB. Media Foundation's decode queue plus swapchain buffers hold active frames while playing; pausing, using static wallpapers, enabling **Sync All** (shared decoder), or closing the window trims memory immediately.
- **Does it hurt gaming FPS?** No — **Auto-pause on fullscreen apps** is enabled by default.
- **Do I need FFmpeg?** No. Windows Media Foundation handles common formats out of the box; if `ffmpeg` is already on your `PATH`, Bloom quietly uses it as a fallback for exotic preview codecs.

---

## License

Released under the [**MIT License**](LICENSE) — free to use, modify, and share.

| Allowed | Condition |
| :--- | :--- |
| Commercial & personal use | Keep the copyright notice |
| Modify & distribute | Provided as-is, without warranty |
