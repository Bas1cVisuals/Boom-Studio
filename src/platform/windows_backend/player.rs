use crate::config::{normalize_windows_path, paths_equivalent, FitMode};
use crate::platform::windows_backend::{attach_to_desktop, to_wide, DesktopHost, OwnedHandle};
use crate::platform::{MonitorInfo, TickOutcome};
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};
use windows::core::{implement, BSTR, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, ID3D11Texture2D,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, IDXGISwapChain2, DXGI_ERROR_DEVICE_HUNG,
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT,
    DXGI_PRESENT_DO_NOT_WAIT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFDXGIDeviceManager, IMFMediaEngine,
    IMFMediaEngineClassFactory, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
    MFCreateAttributes, MFCreateDXGIDeviceManager, MFStartup, MFVideoNormalizedRect, MFARGB,
    MFSTARTUP_FULL, MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT_CANPLAY,
    MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

static REGISTER_HOST_CLASS: Once = Once::new();

pub fn init_media_foundation() -> Result<()> {
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup failed") }
}

pub fn shutdown_media_foundation() {
    unsafe {
        let _ = windows::Win32::Media::MediaFoundation::MFShutdown();
    }
}

pub fn is_dxgi_device_lost_hr(hr: i32) -> bool {
    hr == DXGI_ERROR_DEVICE_REMOVED.0
        || hr == DXGI_ERROR_DEVICE_RESET.0
        || hr == DXGI_ERROR_DEVICE_HUNG.0
}

#[implement(IMFMediaEngineNotify)]
struct MediaEngineNotify {
    can_play: Arc<AtomicBool>,
    has_error: Arc<AtomicBool>,
    error_code: Arc<AtomicU32>,
}

impl IMFMediaEngineNotify_Impl for MediaEngineNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, param2: u32) -> windows::core::Result<()> {
        match event as i32 {
            x if x == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0
                || x == MF_MEDIA_ENGINE_EVENT_CANPLAY.0 =>
            {
                self.can_play.store(true, Ordering::SeqCst);
            }
            x if x == MF_MEDIA_ENGINE_EVENT_ERROR.0 => {
                self.error_code.store(param2, Ordering::SeqCst);
                self.has_error.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
        Ok(())
    }
}

/// RAII wrapper ensuring `DestroyWindow` runs if initialization fails partway through `new()`.
struct OwnedHwnd(HWND);

impl OwnedHwnd {
    fn raw(&self) -> HWND {
        self.0
    }
}

impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

struct DCompState {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

struct SharedMediaCore {
    _notify: IMFMediaEngineNotify,
    media_engine: IMFMediaEngine,
    _dxgi_manager: IMFDXGIDeviceManager,
    d3d_device: ID3D11Device,
    can_play: Arc<AtomicBool>,
    has_error: Arc<AtomicBool>,
    error_code: Arc<AtomicU32>,
    started_playback: bool,
    paused: bool,
    source_path: PathBuf,
    video_width: u32,
    video_height: u32,
    last_frame_at: Option<Instant>,
    last_frame_seq: u64,
}

impl Drop for SharedMediaCore {
    fn drop(&mut self) {
        unsafe {
            let _ = self.media_engine.Shutdown();
        }
    }
}

/// Returns true when a sibling monitor sharing the same decoder already received
/// a fresh frame within the current tick window, avoiding double-advancing the decoder.
fn should_reuse_shared_frame(
    last_frame_at: Option<Instant>,
    last_frame_seq: u64,
    consumer_seq: u64,
    now: Instant,
) -> bool {
    if last_frame_seq == 0 || last_frame_seq == consumer_seq {
        return false;
    }
    last_frame_at
        .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(12))
        .unwrap_or(false)
}

pub struct VideoWallpaperPlayer {
    core: Rc<RefCell<SharedMediaCore>>,
    waitable_handle: Option<OwnedHandle>,
    _dcomp: Option<DCompState>,
    swap_chain: IDXGISwapChain1,
    hwnd: OwnedHwnd,
    last_rendered_seq: u64,
    frame_slot_ready: bool,
    render_mode: &'static str,
    fit_mode: FitMode,
    monitor_bounds: (i32, i32, i32, i32),
    target_width: u32,
    target_height: u32,
}

impl VideoWallpaperPlayer {
    /// Creates a new player, or reuses `existing`'s hardware `IMFMediaEngine` + `ID3D11Device`
    /// when both monitors play the same video source (single-decode multi-monitor sync).
    pub fn new_or_share(
        host: DesktopHost,
        monitor: &MonitorInfo,
        video_path: &Path,
        fit_mode: FitMode,
        muted: bool,
        volume: f32,
        existing: Option<&VideoWallpaperPlayer>,
    ) -> Result<Self> {
        let hwnd = OwnedHwnd(create_host_window(monitor)?);
        attach_to_desktop(hwnd.raw(), host, monitor)?;

        let target_width = monitor.width.max(1) as u32;
        let target_height = monitor.height.max(1) as u32;
        let clean_path = normalize_windows_path(video_path.to_path_buf());

        let core = if let Some(sibling) = existing.filter(|p| p.matches_source(&clean_path)) {
            Rc::clone(&sibling.core)
        } else {
            let d3d_device = create_d3d11_device()?;

            let mut reset_token: u32 = 0;
            let mut dxgi_manager: Option<IMFDXGIDeviceManager> = None;
            unsafe {
                MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_manager)?;
                let mgr = dxgi_manager
                    .as_ref()
                    .context("MFCreateDXGIDeviceManager returned None")?;
                mgr.ResetDevice(&d3d_device, reset_token)?;
            }
            let dxgi_manager = dxgi_manager.unwrap();

            let can_play = Arc::new(AtomicBool::new(false));
            let has_error = Arc::new(AtomicBool::new(false));
            let error_code = Arc::new(AtomicU32::new(0));
            let notify: IMFMediaEngineNotify = MediaEngineNotify {
                can_play: can_play.clone(),
                has_error: has_error.clone(),
                error_code: error_code.clone(),
            }
            .into();

            let media_engine = unsafe {
                let mut attrs: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs, 3)?;
                let attrs = attrs.context("MFCreateAttributes returned None")?;
                attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &dxgi_manager)?;
                attrs.SetUINT32(
                    &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                    DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                )?;
                attrs.SetUnknown(
                    &windows::Win32::Media::MediaFoundation::MF_MEDIA_ENGINE_CALLBACK,
                    &notify,
                )?;

                let factory: IMFMediaEngineClassFactory =
                    CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
                factory.CreateInstance(0, &attrs)?
            };

            let url = BSTR::from(clean_path.to_string_lossy().as_ref());
            let effective_vol = if muted {
                0.0
            } else {
                volume.clamp(0.0, 1.0) as f64
            };
            unsafe {
                media_engine.SetLoop(BOOL(1))?;
                media_engine.SetMuted(BOOL::from(muted))?;
                media_engine.SetVolume(effective_vol)?;
                media_engine.SetAutoPlay(BOOL(1))?;
                media_engine.SetSource(&url)?;
            }

            Rc::new(RefCell::new(SharedMediaCore {
                _notify: notify,
                media_engine,
                _dxgi_manager: dxgi_manager,
                d3d_device,
                can_play,
                has_error,
                error_code,
                started_playback: false,
                paused: false,
                source_path: clean_path,
                video_width: 0,
                video_height: 0,
                last_frame_at: None,
                last_frame_seq: 0,
            }))
        };

        let (swap_chain, waitable_handle, dcomp, render_mode) = {
            let c = core.borrow();
            create_swap_chain(&c.d3d_device, hwnd.raw(), target_width, target_height)?
        };

        Ok(Self {
            core,
            waitable_handle,
            _dcomp: dcomp,
            swap_chain,
            hwnd,
            last_rendered_seq: 0,
            frame_slot_ready: false,
            render_mode,
            fit_mode,
            monitor_bounds: (monitor.left, monitor.top, monitor.width, monitor.height),
            target_width,
            target_height,
        })
    }

    pub fn is_shared(&self) -> bool {
        Rc::strong_count(&self.core) > 1
    }

    pub fn matches_source(&self, path: &Path) -> bool {
        paths_equivalent(&self.core.borrow().source_path, path)
    }

    pub fn render_mode(&self) -> &'static str {
        self.render_mode
    }

    pub fn monitor_bounds(&self) -> (i32, i32, i32, i32) {
        self.monitor_bounds
    }

    pub fn source_path(&self) -> PathBuf {
        self.core.borrow().source_path.clone()
    }

    pub fn is_errored(&self) -> bool {
        self.core.borrow().has_error.load(Ordering::SeqCst)
    }

    pub fn set_fit_mode(&mut self, fit_mode: FitMode) {
        self.fit_mode = fit_mode;
    }

    pub fn set_audio(&self, muted: bool, volume: f32) {
        let effective_vol = if muted {
            0.0
        } else {
            volume.clamp(0.0, 1.0) as f64
        };
        let c = self.core.borrow();
        unsafe {
            let _ = c.media_engine.SetMuted(BOOL::from(muted));
            let _ = c.media_engine.SetVolume(effective_vol);
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        let mut c = self.core.borrow_mut();
        if c.paused == paused {
            return;
        }
        c.paused = paused;
        unsafe {
            if paused {
                let _ = c.media_engine.Pause();
            } else if c.can_play.load(Ordering::SeqCst) {
                let _ = c.media_engine.Play();
            }
        }
    }

    pub fn tick_frame(&mut self) -> TickOutcome {
        let (video_width, video_height) = {
            let mut c = self.core.borrow_mut();
            if c.has_error.load(Ordering::SeqCst) {
                return TickOutcome::MediaError(c.error_code.load(Ordering::SeqCst));
            }

            if c.can_play.load(Ordering::SeqCst) {
                if c.video_width == 0 || c.video_height == 0 {
                    unsafe {
                        let mut vw = 0u32;
                        let mut vh = 0u32;
                        if c.media_engine
                            .GetNativeVideoSize(Some(&mut vw), Some(&mut vh))
                            .is_ok()
                            && vw > 0
                            && vh > 0
                        {
                            c.video_width = vw;
                            c.video_height = vh;
                        }
                    }
                }

                if !c.started_playback && !c.paused {
                    c.started_playback = true;
                    unsafe {
                        let _ = c.media_engine.Play();
                    }
                }
            }

            if c.paused {
                return TickOutcome::Idle;
            }

            let now = Instant::now();
            if should_reuse_shared_frame(
                c.last_frame_at,
                c.last_frame_seq,
                self.last_rendered_seq,
                now,
            ) {
                self.last_rendered_seq = c.last_frame_seq;
            } else {
                let Ok(pts) = (unsafe { c.media_engine.OnVideoStreamTick() }) else {
                    return TickOutcome::Idle;
                };
                if pts < 0 {
                    return TickOutcome::Idle;
                }
                c.last_frame_seq = c.last_frame_seq.wrapping_add(1).max(1);
                c.last_frame_at = Some(now);
                self.last_rendered_seq = c.last_frame_seq;
            }

            (c.video_width, c.video_height)
        };

        unsafe {
            // Wait for a free DXGI swap-chain buffer ONLY after MediaEngine confirms a video frame
            // is due, and track `frame_slot_ready` so a signaled semaphore token is never consumed
            // and dropped without a matching Present().
            if !consume_waitable_slot(&mut self.frame_slot_ready, self.waitable_handle.as_ref()) {
                return TickOutcome::Skipped;
            }

            let backbuffer = match self.swap_chain.GetBuffer::<ID3D11Texture2D>(0) {
                Ok(bb) => bb,
                Err(e) => {
                    let hr = e.code().0;
                    if is_dxgi_device_lost_hr(hr) {
                        return TickOutcome::DeviceLost(self.device_removed_reason_or(hr));
                    }
                    return TickOutcome::Skipped;
                }
            };

            let (src_norm, dst_rect) = compute_rects(
                video_width,
                video_height,
                self.target_width,
                self.target_height,
                self.fit_mode,
            );
            let border = MFARGB {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbAlpha: 255,
            };

            let transfer_res = {
                let c = self.core.borrow();
                c.media_engine.TransferVideoFrame(
                    &backbuffer,
                    Some(&src_norm),
                    &dst_rect,
                    Some(&border),
                )
            };
            if let Err(e) = transfer_res {
                let hr = e.code().0;
                if is_dxgi_device_lost_hr(hr) {
                    return TickOutcome::DeviceLost(self.device_removed_reason_or(hr));
                }
                return TickOutcome::Skipped;
            }

            // Flip-model swap chains are DWM-composed tear-free even with SyncInterval = 0;
            // non-waitable fallback uses DXGI_PRESENT_DO_NOT_WAIT to remain non-blocking.
            let flags = if self.waitable_handle.is_some() {
                DXGI_PRESENT(0)
            } else {
                DXGI_PRESENT_DO_NOT_WAIT
            };
            let hr = self.swap_chain.Present(0, flags);
            if hr.is_err() {
                if hr == DXGI_ERROR_WAS_STILL_DRAWING {
                    return TickOutcome::Skipped;
                }
                if is_dxgi_device_lost_hr(hr.0) {
                    return TickOutcome::DeviceLost(self.device_removed_reason_or(hr.0));
                }
                return TickOutcome::Skipped;
            }

            self.frame_slot_ready = false;
            let _ = self.hwnd.raw();
            TickOutcome::Presented
        }
    }

    fn device_removed_reason_or(&self, fallback_hr: i32) -> i32 {
        let c = self.core.borrow();
        unsafe {
            match c.d3d_device.GetDeviceRemovedReason() {
                Ok(()) => fallback_hr,
                Err(e) => e.code().0,
            }
        }
    }
}

pub fn compute_rects(
    vw: u32,
    vh: u32,
    tw: u32,
    th: u32,
    fit: FitMode,
) -> (MFVideoNormalizedRect, RECT) {
    let full_dst = RECT {
        left: 0,
        top: 0,
        right: tw as i32,
        bottom: th as i32,
    };
    let full_src = MFVideoNormalizedRect {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };

    if vw == 0 || vh == 0 || tw == 0 || th == 0 || fit == FitMode::Stretch {
        return (full_src, full_dst);
    }

    let video_aspect = vw as f32 / vh as f32;
    let target_aspect = tw as f32 / th as f32;

    match fit {
        FitMode::Fill => {
            if (video_aspect - target_aspect).abs() < 0.001 {
                (full_src, full_dst)
            } else if video_aspect > target_aspect {
                let keep_w = target_aspect / video_aspect;
                let margin = (1.0 - keep_w) * 0.5;
                (
                    MFVideoNormalizedRect {
                        left: margin,
                        top: 0.0,
                        right: 1.0 - margin,
                        bottom: 1.0,
                    },
                    full_dst,
                )
            } else {
                let keep_h = video_aspect / target_aspect;
                let margin = (1.0 - keep_h) * 0.5;
                (
                    MFVideoNormalizedRect {
                        left: 0.0,
                        top: margin,
                        right: 1.0,
                        bottom: 1.0 - margin,
                    },
                    full_dst,
                )
            }
        }
        FitMode::Fit => {
            if (video_aspect - target_aspect).abs() < 0.001 {
                (full_src, full_dst)
            } else if video_aspect > target_aspect {
                let scaled_h = (tw as f32 / video_aspect).round() as i32;
                let top = ((th as i32 - scaled_h) / 2).max(0);
                (
                    full_src,
                    RECT {
                        left: 0,
                        top,
                        right: tw as i32,
                        bottom: top + scaled_h,
                    },
                )
            } else {
                let scaled_w = (th as f32 * video_aspect).round() as i32;
                let left = ((tw as i32 - scaled_w) / 2).max(0);
                (
                    full_src,
                    RECT {
                        left,
                        top: 0,
                        right: left + scaled_w,
                        bottom: th as i32,
                    },
                )
            }
        }
        FitMode::Stretch => (full_src, full_dst),
    }
}

fn create_d3d11_device() -> Result<ID3D11Device> {
    let feature_levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];

    let mut device: Option<ID3D11Device> = None;
    let res = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };

    if res.is_err() {
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
    }

    let dev = device.context("D3D11CreateDevice returned None")?;
    if let Ok(mt) = windows::core::Interface::cast::<ID3D11Multithread>(&dev) {
        unsafe {
            let _ = mt.SetMultithreadProtected(BOOL(1));
        }
    }
    Ok(dev)
}

fn extract_waitable_handle(swap_chain: &IDXGISwapChain1) -> Option<OwnedHandle> {
    if let Ok(sc2) = windows::core::Interface::cast::<IDXGISwapChain2>(swap_chain) {
        unsafe {
            let _ = sc2.SetMaximumFrameLatency(1);
            return OwnedHandle::new(sc2.GetFrameLatencyWaitableObject());
        }
    }
    None
}

fn try_create_dcomp_swap_chain(
    device: &ID3D11Device,
    dxgi_device: &IDXGIDevice,
    factory: &IDXGIFactory2,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Option<(
    IDXGISwapChain1,
    Option<OwnedHandle>,
    DCompState,
    &'static str,
)> {
    unsafe {
        let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(dxgi_device).ok()?;
        let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, BOOL(1)).ok()?;
        let dcomp_visual = dcomp_device.CreateVisual().ok()?;

        let mut desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };

        let (sc, waitable, mode) =
            if let Ok(sc) = factory.CreateSwapChainForComposition(device, &desc, None) {
                let w = extract_waitable_handle(&sc);
                (sc, w, "dcomp-waitable-flip")
            } else {
                desc.Flags = 0;
                let sc = factory
                    .CreateSwapChainForComposition(device, &desc, None)
                    .ok()?;
                (sc, None, "dcomp-flip")
            };

        let content: windows::core::IUnknown = windows::core::Interface::cast(&sc).ok()?;
        dcomp_visual.SetContent(&content).ok()?;
        dcomp_target.SetRoot(&dcomp_visual).ok()?;
        dcomp_device.Commit().ok()?;

        Some((
            sc,
            waitable,
            DCompState {
                _device: dcomp_device,
                _target: dcomp_target,
                _visual: dcomp_visual,
            },
            mode,
        ))
    }
}

fn create_swap_chain(
    device: &ID3D11Device,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Result<(
    IDXGISwapChain1,
    Option<OwnedHandle>,
    Option<DCompState>,
    &'static str,
)> {
    unsafe {
        let dxgi_device: IDXGIDevice = windows::core::Interface::cast(device)?;
        let adapter = dxgi_device.GetAdapter()?;
        let factory: IDXGIFactory2 = adapter.GetParent()?;

        // Prefer DirectComposition so hardware flip-model swap chains composite cleanly on
        // Windows 11 24H2 Raised Desktop (WS_CHILD | WS_EX_LAYERED under Progman) and classic WorkerW.
        if let Some((sc, waitable, dcomp, mode)) =
            try_create_dcomp_swap_chain(device, &dxgi_device, &factory, hwnd, width, height)
        {
            return Ok((sc, waitable, Some(dcomp), mode));
        }

        let mut desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };

        if let Ok(sc) = factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None) {
            let waitable = extract_waitable_handle(&sc);
            return Ok((sc, waitable, None, "hwnd-waitable-flip"));
        }

        // Fallback if waitable flip-model is unsupported on legacy driver
        desc.Flags = 0;
        if let Ok(sc) = factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None) {
            return Ok((sc, None, None, "hwnd-flip"));
        }

        desc.BufferCount = 1;
        desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
        let sc = factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None)?;
        Ok((sc, None, None, "hwnd-blt"))
    }
}

fn create_host_window(monitor: &MonitorInfo) -> Result<HWND> {
    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = to_wide("AurapaperWallpaperHost");
        REGISTER_HOST_CLASS.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let title = to_wide("AurapaperHost");
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            monitor.left,
            monitor.top,
            monitor.width,
            monitor.height,
            None,
            None,
            hinstance,
            None,
        )?;
        Ok(hwnd)
    }
}

fn consume_waitable_slot(slot_ready: &mut bool, waitable: Option<&OwnedHandle>) -> bool {
    if *slot_ready {
        return true;
    }
    let Some(handle) = waitable else {
        return true;
    };
    let wait_res = unsafe { WaitForSingleObjectEx(handle.raw(), 0, false) };
    if wait_res == WAIT_OBJECT_0 {
        *slot_ready = true;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};

    #[test]
    fn waitable_slot_does_not_reconsume_semaphore_until_present() {
        let ev = unsafe { CreateEventW(None, false, true, PCWSTR::null()) }.expect("event");
        let handle = OwnedHandle::new(ev).expect("valid handle");
        let mut slot_ready = false;

        // Consumes initial signal
        assert!(consume_waitable_slot(&mut slot_ready, Some(&handle)));
        assert!(slot_ready);

        // Even before Present resets slot_ready, transient retries keep the acquired slot
        assert!(consume_waitable_slot(&mut slot_ready, Some(&handle)));
        assert!(slot_ready);

        // After Present resets slot_ready, next tick blocks/skips until DWM signals again
        slot_ready = false;
        assert!(!consume_waitable_slot(&mut slot_ready, Some(&handle)));
        assert!(!slot_ready);

        // When DWM signals retirement, next tick acquires slot cleanly
        unsafe { SetEvent(ev).expect("SetEvent") };
        assert!(consume_waitable_slot(&mut slot_ready, Some(&handle)));
        assert!(slot_ready);
    }

    #[test]
    fn fill_crops_wider_video_horizontally() {
        let (src, dst) = compute_rects(3840, 1080, 1920, 1080, FitMode::Fill);
        assert!((src.left - 0.25).abs() < 0.01);
        assert!((src.right - 0.75).abs() < 0.01);
        assert_eq!(dst.right, 1920);
        assert_eq!(dst.bottom, 1080);
    }

    #[test]
    fn fit_letterboxes_wider_video_vertically() {
        let (src, dst) = compute_rects(1920, 1080, 1080, 1080, FitMode::Fit);
        assert_eq!(src.left, 0.0);
        assert_eq!(src.right, 1.0);
        assert_eq!(dst.left, 0);
        assert_eq!(dst.right, 1080);
        assert!(dst.top > 0);
        assert!(dst.bottom < 1080);
    }

    #[test]
    fn stretch_uses_full_source_and_target() {
        let (src, dst) = compute_rects(1280, 720, 2560, 1080, FitMode::Stretch);
        assert_eq!(
            (src.left, src.top, src.right, src.bottom),
            (0.0, 0.0, 1.0, 1.0)
        );
        assert_eq!(
            (dst.left, dst.top, dst.right, dst.bottom),
            (0, 0, 2560, 1080)
        );
    }

    #[test]
    fn identifies_dxgi_device_loss_hresults() {
        assert!(is_dxgi_device_lost_hr(DXGI_ERROR_DEVICE_REMOVED.0));
        assert!(is_dxgi_device_lost_hr(DXGI_ERROR_DEVICE_RESET.0));
        assert!(is_dxgi_device_lost_hr(DXGI_ERROR_DEVICE_HUNG.0));
        assert!(!is_dxgi_device_lost_hr(DXGI_ERROR_WAS_STILL_DRAWING.0));
    }

    #[test]
    fn shared_frame_reuse_syncs_sibling_monitor_without_double_advancing() {
        let now = Instant::now();
        // No frame yet -> must not reuse
        assert!(!should_reuse_shared_frame(None, 0, 0, now));
        // Fresh frame produced (seq 1) for consumer still at seq 0 -> reuse!
        assert!(should_reuse_shared_frame(
            Some(now),
            1,
            0,
            now + Duration::from_millis(2)
        ));
        // Same consumer already rendered seq 1 -> do not reuse, advance decoder
        assert!(!should_reuse_shared_frame(
            Some(now),
            1,
            1,
            now + Duration::from_millis(2)
        ));
        // Stale frame (>12ms old) -> advance decoder
        assert!(!should_reuse_shared_frame(
            Some(now),
            1,
            0,
            now + Duration::from_millis(20)
        ));
    }
}
