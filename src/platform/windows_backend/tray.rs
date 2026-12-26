use crate::platform::windows_backend::to_wide;
use crate::platform::{PlatformEvent, TrayStateSnapshot};
use anyhow::Result;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, GetCursorPos, GetWindowLongPtrW, KillTimer, PostMessageW,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    TrackPopupMenu, GWLP_USERDATA, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

pub const WM_TRAYICON: u32 = WM_APP + 10;
const TIMER_FRAME_ID: usize = 1;
const TIMER_WATCHER_ID: usize = 2;
const TIMER_VOLUME_SAVE_ID: usize = 3;

const CMD_OPEN: usize = 1001;
const CMD_TOGGLE_PAUSE: usize = 1002;
const CMD_TOGGLE_MUTE: usize = 1003;
const CMD_TOGGLE_STARTUP: usize = 1004;
const CMD_QUIT: usize = 1005;

const WTS_SESSION_LOCK_CODE: usize = 0x7;
const WTS_SESSION_UNLOCK_CODE: usize = 0x8;
const PBT_APMSUSPEND_CODE: usize = 0x0004;
const PBT_APMRESUMESUSPEND_CODE: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC_CODE: usize = 0x0012;

struct TrayContext {
    callback: Box<dyn Fn(PlatformEvent)>,
    state_fn: Box<dyn Fn() -> TrayStateSnapshot>,
    taskbar_created_msg: u32,
    hicon: HICON,
}

pub struct TrayHost {
    pub hwnd: HWND,
    hicon: HICON,
}

impl TrayHost {
    pub fn new(
        callback: impl Fn(PlatformEvent) + 'static,
        state_fn: impl Fn() -> TrayStateSnapshot + 'static,
    ) -> Result<Self> {
        let hicon = create_aurapaper_icon();
        let taskbar_created_msg =
            unsafe { RegisterWindowMessageW(PCWSTR(to_wide("TaskbarCreated").as_ptr())) };

        let ctx = Box::new(TrayContext {
            callback: Box::new(callback),
            state_fn: Box::new(state_fn),
            taskbar_created_msg,
            hicon,
        });
        let ctx_ptr = Box::into_raw(ctx);

        unsafe {
            let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
            let cls = to_wide("AurapaperTrayWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinstance,
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let title = to_wide("Bloom Live Wallpaper Studio Tray");
            let hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                None,
            )?;

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            add_tray_icon(hwnd, hicon, "Bloom Live Wallpaper Studio");

            Ok(Self { hwnd, hicon })
        }
    }

    pub fn set_frame_timer(&self, active: bool, interval_ms: u32) {
        unsafe {
            if active {
                SetTimer(self.hwnd, TIMER_FRAME_ID, interval_ms.max(8), None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_FRAME_ID);
            }
        }
    }

    pub fn set_watcher_timer(&self, active: bool) {
        unsafe {
            if active {
                SetTimer(self.hwnd, TIMER_WATCHER_ID, 500, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_WATCHER_ID);
            }
        }
    }

    pub fn set_volume_save_timer(&self, active: bool) {
        unsafe {
            if active {
                SetTimer(self.hwnd, TIMER_VOLUME_SAVE_ID, 350, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_VOLUME_SAVE_ID);
            }
        }
    }

    pub fn update_tooltip(&self, tip: &str) {
        unsafe {
            let mut nid = build_nid(self.hwnd, self.hicon, tip);
            nid.uFlags = NIF_TIP;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_FRAME_ID);
            let _ = KillTimer(self.hwnd, TIMER_WATCHER_ID);
            let _ = KillTimer(self.hwnd, TIMER_VOLUME_SAVE_ID);
            let _ = WTSUnRegisterSessionNotification(self.hwnd);

            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);

            let ctx_ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut TrayContext;
            if !ctx_ptr.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ctx_ptr));
            }
            let _ = DestroyWindow(self.hwnd);
            if !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

unsafe fn build_nid(hwnd: HWND, hicon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: hicon,
        ..Default::default()
    };
    let wide = to_wide(tip);
    let n = wide.len().min(nid.szTip.len() - 1);
    nid.szTip[..n].copy_from_slice(&wide[..n]);
    nid
}

unsafe fn add_tray_icon(hwnd: HWND, hicon: HICON, tip: &str) {
    let nid = build_nid(hwnd, hicon, tip);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayContext;
    if !ctx_ptr.is_null() {
        let ctx = &*ctx_ptr;

        if msg == ctx.taskbar_created_msg && ctx.taskbar_created_msg != 0 {
            add_tray_icon(hwnd, ctx.hicon, "Bloom Live Wallpaper Studio");
            (ctx.callback)(PlatformEvent::TaskbarCreated);
            return LRESULT(0);
        }

        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_FRAME_ID {
                    (ctx.callback)(PlatformEvent::FrameTick);
                } else if wparam.0 == TIMER_WATCHER_ID {
                    (ctx.callback)(PlatformEvent::WatcherTick);
                } else if wparam.0 == TIMER_VOLUME_SAVE_ID {
                    let _ = KillTimer(hwnd, TIMER_VOLUME_SAVE_ID);
                    (ctx.callback)(PlatformEvent::VolumeSaveTick);
                }
                return LRESULT(0);
            }
            WM_DISPLAYCHANGE => {
                (ctx.callback)(PlatformEvent::DisplayChanged);
                return LRESULT(0);
            }
            WM_WTSSESSION_CHANGE => {
                if wparam.0 == WTS_SESSION_LOCK_CODE {
                    (ctx.callback)(PlatformEvent::SessionLocked(true));
                } else if wparam.0 == WTS_SESSION_UNLOCK_CODE {
                    (ctx.callback)(PlatformEvent::SessionLocked(false));
                }
                return LRESULT(0);
            }
            WM_POWERBROADCAST => {
                if wparam.0 == PBT_APMSUSPEND_CODE {
                    (ctx.callback)(PlatformEvent::PowerSuspend);
                } else if wparam.0 == PBT_APMRESUMEAUTOMATIC_CODE
                    || wparam.0 == PBT_APMRESUMESUSPEND_CODE
                {
                    (ctx.callback)(PlatformEvent::PowerResume);
                }
                return LRESULT(1);
            }
            WM_TRAYICON => {
                let mouse_msg = (lparam.0 & 0xFFFF) as u32;
                if mouse_msg == WM_LBUTTONUP || mouse_msg == WM_LBUTTONDBLCLK {
                    (ctx.callback)(PlatformEvent::OpenUi);
                } else if mouse_msg == WM_RBUTTONUP {
                    show_context_menu(hwnd, ctx);
                }
                return LRESULT(0);
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xFFFF;
                match id {
                    CMD_OPEN => (ctx.callback)(PlatformEvent::OpenUi),
                    CMD_TOGGLE_PAUSE => (ctx.callback)(PlatformEvent::TogglePause),
                    CMD_TOGGLE_MUTE => (ctx.callback)(PlatformEvent::ToggleMute),
                    CMD_TOGGLE_STARTUP => (ctx.callback)(PlatformEvent::ToggleStartup),
                    CMD_QUIT => (ctx.callback)(PlatformEvent::Quit),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn show_context_menu(hwnd: HWND, ctx: &TrayContext) {
    let snap = (ctx.state_fn)();
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    let open_txt = to_wide("Open Bloom Studio");
    let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, PCWSTR(open_txt.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

    if snap.has_live {
        let pause_txt = to_wide(if snap.paused {
            "Resume Live Wallpaper"
        } else {
            "Pause Live Wallpaper"
        });
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_TOGGLE_PAUSE,
            PCWSTR(pause_txt.as_ptr()),
        );

        let mute_txt = to_wide("Mute Audio");
        let mute_flags = MF_STRING | if snap.muted { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, mute_flags, CMD_TOGGLE_MUTE, PCWSTR(mute_txt.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    }

    let startup_txt = to_wide("Launch on Windows Startup");
    let startup_flags = MF_STRING
        | if snap.startup {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
    let _ = AppendMenuW(
        menu,
        startup_flags,
        CMD_TOGGLE_STARTUP,
        PCWSTR(startup_txt.as_ptr()),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

    let quit_txt = to_wide("Quit Bloom Studio");
    let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(quit_txt.as_ptr()));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        None,
    );
    if cmd.0 > 0 {
        let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(cmd.0 as usize), LPARAM(0));
    }
    let _ = DestroyMenu(menu);
}

pub fn generate_icon_rgba(size: i32) -> Vec<u8> {
    let target = size.max(16) as u32;
    let bytes = include_bytes!("../../ui/logo.png");
    if let Ok(img) = image::load_from_memory(bytes) {
        let resized = img
            .resize_exact(target, target, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        return resized.into_raw();
    }
    vec![0u8; (target * target * 4) as usize]
}

fn create_aurapaper_icon() -> HICON {
    const SIZE: i32 = 32;
    let rgba = generate_icon_rgba(SIZE);
    let mut pixels = vec![0u32; (SIZE * SIZE) as usize];
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        pixels[i] = ((px[3] as u32) << 24)
            | ((px[0] as u32) << 16)
            | ((px[1] as u32) << 8)
            | (px[2] as u32);
    }

    unsafe {
        let hdc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm_color) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc);
            return HICON::default();
        };

        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr() as *const u8,
                bits as *mut u8,
                pixels.len() * 4,
            );
        }

        let mask = vec![0u8; ((SIZE * SIZE) / 8) as usize];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask.as_ptr() as *const _));

        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();

        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        let _ = DeleteDC(hdc);
        icon
    }
}
