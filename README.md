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
  <strong>A fast, minimal, multi-monitor live &amp; static wallpaper engine for Windows (with Linux &amp; macOS support).</strong><br/>
  Built with a <strong>100% native Rust playback engine</strong> and an <strong>on-demand WebView2 studio UI</strong> that unloads completely when closed to the system tray.
</p>

---

## Download & Install

No coding or build tools needed — grab the installer for your device from the [**Latest Releases page**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest):

| Platform | Architecture | Recommended Installer | Portable Binary |
| :--- | :--- | :--- | :--- |
| **Windows 10 / 11** | `x86_64` *(Most PCs)* | [**`BloomStudio-Setup-x86_64.exe`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BloomStudio-Setup-x86_64.exe) | [`Bloom-Studio-windows-x86_64.exe`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/Bloom-Studio-windows-x86_64.exe) |
| **Windows 11 on ARM** | `ARM64` *(Snapdragon X)* | [**`BloomStudio-Setup-arm64.exe`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BloomStudio-Setup-arm64.exe) | [`Bloom-Studio-windows-arm64.exe`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/Bloom-Studio-windows-arm64.exe) |
| **Ubuntu / Debian** | `x86_64` | [**`boom-studio_2.1.0_amd64.deb`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v2.1.0/boom-studio_2.1.0_amd64.deb) | [`boom-studio-linux-x86_64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-linux-x86_64.tar.gz) |
| **Linux ARM64 / Raspberry Pi** | `ARM64` | [**`boom-studio_2.1.0_arm64.deb`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/download/v2.1.0/boom-studio_2.1.0_arm64.deb) | [`boom-studio-linux-arm64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-linux-arm64.tar.gz) |
| **macOS** | `ARM64` *(Apple Silicon)* | [**`BoomStudio-macOS-arm64.dmg`**](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/BoomStudio-macOS-arm64.dmg) | [`boom-studio-macos-arm64.tar.gz`](https://github.com/Bas1cVisuals/Bloom-Studio/releases/latest/download/boom-studio-macos-arm64.tar.gz) |

> **Windows SmartScreen:** Because the app is brand-new and unsigned, Windows may show *"Windows protected your PC"* — click **More info → Run anyway**. Every release includes `SHA256SUMS.txt` so you can verify downloads.

---

## Why Bloom Studio Exists (How It Started)

Windows still doesn't include built-in live video wallpaper support, and most third-party alternatives feel heavy: they bundle an entire browser (150 MB+ downloads), keep Chromium processes running 24/7, or compete with games for GPU time.

**Bloom Live Wallpaper Studio** started as a simple idea:

> *What if a wallpaper engine behaved like a disciplined native utility — quiet while you work, invisible while you game, sharp on multiple monitors, and genuinely enjoyable to open?*

The result is a **1.8 MB** standalone app with a clean monochrome **Minimal Studio + Visual Desk** interface that stays out of your way the moment you close it.

---

## How It Works (Honest Architecture)

Bloom splits the app into **two lightweight layers** so you get both native performance *and* a crisp modern UI:

```mermaid
flowchart LR
    subgraph Engine ["Always-On Native Rust Engine (~1.8 MB)"]
        MF["Media Foundation + D3D11 + DirectComposition"]
        Tray["System Tray, Hot-Plug & Auto-Pause Watcher"]
        Thumb["3-Tier Wide-Codec Thumbnail Pipeline"]
        Upd["Signed Ed25519 / SHA-256 Updater"]
    end

    subgraph UI ["On-Demand Studio UI (Closed = Destroyed)"]
        WV["OS WebView2 (via wry) — HTML / CSS / JS"]
    end

    WV <-->|"Strict origin-checked IPC"| Engine
```

1. **The Engine (Pure Rust — always runs while your wallpaper is active):**
   - Renders live videos on Windows using **Direct3D 11 + DirectComposition + Media Foundation** (supporting both classic `WorkerW` and **Windows 11 24H2+ `Progman`** desktop layering).
   - Applies static wallpapers natively (`IDesktopWallpaper` on Windows) with **0% GPU** and **zero idle timers**.
   - Watches for fullscreen apps/games, battery/Energy Saver, session lock (`Win+L`), sleep/wake, Explorer restarts (`TaskbarCreated`), and monitor hot-plugs.
2. **The Studio UI (On-Demand WebView2 via `wry` — zero Electron, zero bundled browser):**
   - Uses the **WebView2 runtime already built into Windows 11/10** (WebKitGTK on Linux, WKWebView on macOS) — that's why the executable is **~1.8 MB** instead of 150 MB+.
   - **Created only when you open the window.** The instant you click **X**, the window hides immediately for 0 ms perceived close latency, **destroys the WebView2 instance**, and trims working-set memory so no browser UI sits in RAM while you work or game.

---

## Why People Should Use Bloom Studio

| What Matters | Typical Heavy Wallpaper Apps | Bloom Live Wallpaper Studio |
| :--- | :--- | :--- |
| **Installer / Binary Size** | 100 – 400+ MB (bundled browser) | **~1.8 MB** native Rust binary |
| **UI RAM While Closed to Tray** | Persistent browser process 24/7 | **Destroyed on close** + auto `trim_memory()` |
| **Static Wallpaper Usage** | Often still keeps engine awake | **0% GPU**, zero idle timers |
| **Multi-Monitor Control** | Nested dropdowns & menus | **Visual Desk** with scaled monitor previews |
| **Video Preview Reliability** | Fails silently on uncommon codecs | **3-tier pipeline** (MF + NV12 + optional `ffmpeg`) |
| **Launch Feel** | White/black blank flash on open | **Flash-free reveal** (hidden until painted) |
| **Updates Security** | Plain downloads | **Ed25519 signature + SHA-256** verification |

---

## Key Features

### Bento Studio Dashboard + Adaptive Glow
- **Minimal Top Bar (No Sidebar)** — Sculpted Ceramic Bloom icon, live pulsing status dot, 1-click **Eco** toggle, Black / White theme switch, Settings, and **`+ Add Media`**.
- **Now Playing Hero Tile** — Full-bleed rounded preview with frosted glass **`Pause` / `Mute` / `Stop`**, **`Fill / Fit / Stretch`**, volume slider, and **`Synced · 1 Shared Decoder`** indicator.
- **Stacked Display Cards + Drag-to-Display** — Click **or drag any wallpaper card straight onto Display 1 or Display 2** to assign it instantly, or toggle **Sync All**.
- **Adaptive Ambient Glow** — Zero-bloat `8×8` `<canvas>` color sampler smoothly tints the studio backlight behind the frosted Bento cards to match your active wallpaper over pure Black (`#09090b`) or White (`#fafafa`).
- **Redesigned Settings** — Grouped cards (`Appearance`, `Performance & Power`, `Displays & Startup`, `Updates`) with custom pill toggle switches.

### Wide-Codec Media Previews (Zero Bloat)
Generates crisp `480×270` cached JPEG previews atomically using a 3-tier fallback chain:
1. **Windows Media Foundation** with `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` + `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS` (H.264, HEVC/H.265, VP8/VP9, AV1, WMV, MOV, WebM).
2. **Pure-Rust `NV12` → `RGBA`** conversion fallback for decoders that don't negotiate RGB32 directly.
3. **Optional system `ffmpeg` fallback** (if installed on your `PATH` — never bundled) for MKV, ProRes, 10-bit codecs, FLV, and animated WebP/GIF.

### Smart Auto-Pause & Memory Discipline
- Automatically pauses live playback when a **fullscreen app or game** is active, when on **battery / Energy Saver**, when **locked (`Win+L`)**, or during **sleep/suspend**.
- Optional **Eco Mode (30 FPS cap)** halves desktop composition wakeups for laptops.
- Automatically trims working-set memory after thumbnail generation completes, after switching/removing active wallpapers, on **Stop**, and on **Close to Tray**.

### Keyboard Shortcuts
| Shortcut | Action |
| :--- | :--- |
| **`Space`** | Pause / Resume live wallpaper |
| **`M`** | Mute / Unmute audio |
| **`G`** | Toggle Eco (30 FPS) mode |
| **`Ctrl+F`** / **`⌘F`** | Focus search |
| **`Esc`** | Close Settings / clear search |

---

## Platform Support

| Feature | Windows (`x64` / `ARM64`) | Linux (`x64` / `ARM64`) | macOS (`ARM64`) |
| :--- | :---: | :---: | :---: |
| **Static Wallpapers** (`PNG`, `JPG`, `WebP`, `BMP`) | Native `IDesktopWallpaper` | `gsettings`, `plasma`, `swww`, `swaybg`, `feh` | Native `osascript` |
| **Live Video** (`MP4`, `WebM`, `MKV`, `MOV`, `WMV`, `AVI`) | D3D11 + DirectComposition + MF | `mpvpaper` (Wayland) / `mpv` (X11) | Planned |
| **Multi-Monitor Visual Desk** | Yes (per-monitor + Sync All) | Display-wide | Display-wide |
| **Auto-Pause on Battery** | `GetSystemPowerStatus` | `/sys/class/power_supply` | `pmset -g batt` |
| **Auto-Pause on Fullscreen / Lock** | Native Win32 + WTS | — | — |
| **System Tray & Autostart** | `Shell_NotifyIconW` + Registry | XDG `.desktop` autostart | — |

---

## Getting Started (Beginner-Friendly)

### Run from Source (Windows)
1. Install [Rust](https://rustup.rs/) and **Visual Studio Build Tools** (*Desktop development with C++*).
2. Clone the repository:
   ```powershell
   git clone https://github.com/Bas1cVisuals/Bloom-Studio.git
   cd Bloom-Studio
   ```
3. Build the optimized release executable:
   ```powershell
   .\build.ps1 -Arch x64
   ```
4. Launch `target\x86_64-pc-windows-msvc\release\boom-studio.exe` — drag and drop any `.mp4`, `.webm`, `.mkv`, `.mov`, `.png`, `.jpg`, or `.webp` file straight into the window!

*(On Windows ARM64 laptops: `rustup target add aarch64-pc-windows-msvc` then `.\build.ps1 -Arch arm64`.)*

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

## Quick FAQ

- **Does Bloom Studio use Electron?** No. It is a native Rust binary (~1.8 MB). It uses the OS's built-in WebView2 only while the Studio window is open, and destroys it when closed to the tray.
- **Why does memory look higher while a 4K live video plays?** A single uncompressed 4K frame is ~33 MB in memory. Media Foundation's decode queue plus dual-monitor swapchains hold active frames while playing; pausing, using static wallpapers, or closing the Studio window trims memory immediately.
- **Does it affect gaming FPS?** Enable **Auto-pause on fullscreen apps** (on by default) so live playback pauses automatically while you game.
- **Do I need FFmpeg?** No. Windows Media Foundation handles common formats out of the box; if you happen to have `ffmpeg` installed on `PATH`, Bloom quietly uses it as a fallback for exotic preview codecs.

---

## How Boom Became Bloom

**Bloom Live Wallpaper Studio** didn't start with a marketing deck — it started with frustration over heavy desktop wallpaper apps that kept a full browser running in RAM while you worked or gamed.

1. **The Early Spark (`Aura Paper`):** A tiny native Rust experiment proving Windows live video wallpapers could run on **Direct3D 11 + DirectComposition + Media Foundation** with an on-demand UI that unloads the moment you close it.
2. **The Performance Push (`Boom Studio` — `v1.0` to `v1.1`):** Separated into a clean standalone project with wide-codec `480×270` thumbnail previews, flash-free launch / instant close, auto `trim_memory()`, real Windows/Linux installers, and a **Single-Decode Shared Multi-Monitor Engine** (`1` decoder shared across synced displays).
3. **Finding the Soul (`Bloom Studio` — `v2.0` to `v2.1`):** The loud name *Boom* didn't match a calm, design-first desktop tool. It evolved into **Bloom** — evoking light, depth, and smooth motion — paired with the **Sculpted Ceramic Bloom icon**, **Adaptive Glow** over pure Black & White, and the **Bento Studio Dashboard** with **drag-to-display** multi-monitor control.

### Where Bloom Goes Next
- **Zero-bloat power features:** Per-monitor occlusion/Game Mode hooks, scene profiles, and optional native HLSL ambient/audio-reactive shaders directly inside Direct3D 11.
- **Uncompromising discipline:** Every future update ships fast, small, signed, and quiet in the tray — built for people who care about both *how their desktop looks* and *how smoothly their PC runs*.

---

## License

Released under the [**MIT License**](LICENSE) — free to use, modify, and share.

| Allowed | Condition |
| :--- | :--- |
| Commercial & personal use | Keep the copyright notice |
| Modify & distribute | Provided as-is, without warranty |
