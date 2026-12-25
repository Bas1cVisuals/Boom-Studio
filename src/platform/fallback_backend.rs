use crate::config::{FitMode, WallpaperKind};
use crate::platform::{
    thumb_cache_path, MonitorInfo, PlatformEvent, TickOutcome, TrayStateSnapshot,
};
use anyhow::Result;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHost;

pub struct PlatformRuntime;

pub fn init_platform() -> Option<PlatformRuntime> {
    Some(PlatformRuntime)
}

pub fn init_worker_thread() {}
pub fn shutdown_worker_thread() {}
pub fn trim_memory() {}
pub fn set_window_titlebar_theme(_raw_hwnd: isize, _dark: bool) {}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    vec![MonitorInfo {
        id: "PRIMARY".to_string(),
        left: 0,
        top: 0,
        width: 1920,
        height: 1080,
        is_primary: true,
    }]
}

pub fn find_wallpaper_host() -> Option<DesktopHost> {
    Some(DesktopHost)
}

pub fn set_static_wallpaper(
    _path: &Path,
    _fit: FitMode,
    _target_monitor: Option<&MonitorInfo>,
) -> Result<()> {
    anyhow::bail!("Static wallpaper backend not implemented for this OS")
}

pub struct VideoWallpaperPlayer;

impl VideoWallpaperPlayer {
    pub fn new(
        _host: DesktopHost,
        _monitor: &MonitorInfo,
        _video_path: &Path,
        _fit_mode: FitMode,
        _muted: bool,
        _volume: f32,
    ) -> Result<Self> {
        anyhow::bail!("Live wallpaper backend not implemented for this OS")
    }

    pub fn monitor_bounds(&self) -> (i32, i32, i32, i32) {
        (0, 0, 1920, 1080)
    }

    pub fn source_path(&self) -> &Path {
        Path::new("")
    }

    pub fn is_errored(&self) -> bool {
        false
    }

    pub fn set_fit_mode(&mut self, _fit_mode: FitMode) {}
    pub fn set_audio(&self, _muted: bool, _volume: f32) {}
    pub fn set_paused(&mut self, _paused: bool) {}
    pub fn tick_frame(&mut self) -> TickOutcome {
        TickOutcome::Idle
    }
}

pub fn is_on_battery() -> bool {
    false
}

pub fn is_fullscreen_app_active() -> bool {
    false
}

pub fn is_startup_enabled() -> bool {
    false
}

pub fn set_startup_enabled(_enabled: bool) -> Result<()> {
    Ok(())
}

pub fn generate_thumbnail(source_path: &Path, kind: WallpaperKind) -> Option<PathBuf> {
    if kind != WallpaperKind::Static {
        return None;
    }
    let out_path = thumb_cache_path(source_path)?;
    if out_path.exists() {
        return Some(out_path);
    }
    let img = image::open(source_path).ok()?;
    let resized = img.resize_to_fill(320, 180, FilterType::Triangle);
    let rgb = resized.to_rgb8();
    let mut file = std::fs::File::create(&out_path).ok()?;
    let mut enc = JpegEncoder::new_with_quality(&mut file, 82);
    enc.encode_image(&rgb).ok()?;
    Some(out_path)
}

pub struct TrayHost;

impl TrayHost {
    pub fn new(
        _callback: impl Fn(PlatformEvent) + 'static,
        _state_fn: impl Fn() -> TrayStateSnapshot + 'static,
    ) -> Result<Self> {
        Ok(Self)
    }

    pub fn set_frame_timer(&self, _active: bool, _interval_ms: u32) {}
    pub fn set_watcher_timer(&self, _active: bool) {}
    pub fn set_volume_save_timer(&self, _active: bool) {}
    pub fn update_tooltip(&self, _tip: &str) {}
}

pub fn generate_icon_rgba(size: i32) -> Vec<u8> {
    vec![0u8; (size * size * 4) as usize]
}
