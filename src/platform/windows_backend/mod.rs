pub mod player;
pub mod thumb;
pub mod tray;

pub use player::{init_media_foundation, shutdown_media_foundation, VideoWallpaperPlayer};
pub use thumb::generate_thumbnail;
pub use tray::{generate_icon_rgba, TrayHost};

use crate::config::FitMode;
use crate::platform::MonitorInfo;
use anyhow::Result;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MapWindowPoints, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Memory::{
    SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, IDesktopWallpaper, SHQueryUserNotificationState, DESKTOP_WALLPAPER_POSITION,
    DWPOS_FILL, DWPOS_FIT, DWPOS_STRETCH, QUNS_BUSY, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SendMessageTimeoutW, SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, GWL_EXSTYLE, GWL_STYLE, HWND_TOP, LWA_ALPHA, SMTO_NORMAL,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WM_LBUTTONUP, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "Bloom Live Wallpaper Studio";

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// RAII wrapper for Win32 kernel `HANDLE`s (`Mutex`, waitable events, etc.).
#[derive(Debug)]
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    pub fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() || handle.0.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub struct PlatformRuntime {
    _mutex: OwnedHandle,
}

impl Drop for PlatformRuntime {
    fn drop(&mut self) {
        shutdown_media_foundation();
        unsafe {
            CoUninitialize();
        }
    }
}

pub fn init_platform() -> Option<PlatformRuntime> {
    let owned_mutex = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = to_wide("Local\\AurapaperSingleInstanceMutex");
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        let owned = OwnedHandle::new(handle)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = to_wide("AurapaperTrayWindow");
            if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !hwnd.0.is_null() {
                    let _ = PostMessageW(
                        hwnd,
                        tray::WM_TRAYICON,
                        WPARAM(0),
                        LPARAM(WM_LBUTTONUP as isize),
                    );
                }
            }
            drop(owned);
            return None;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        owned
    };
    let _ = init_media_foundation();
    Some(PlatformRuntime {
        _mutex: owned_mutex,
    })
}

pub fn init_worker_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

pub fn shutdown_worker_thread() {
    unsafe {
        CoUninitialize();
    }
}

/// Asks Windows to trim freed UI/WebView pages from the working set when hiding to tray.
pub fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

pub fn set_window_titlebar_theme(raw_hwnd: isize, dark: bool) {
    unsafe {
        let hwnd = HWND(raw_hwnd as *mut _);
        let val = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..len]);
            list.push(MonitorInfo {
                id: name,
                left: r.left,
                top: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                is_primary: (info.monitorInfo.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(callback),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHost {
    pub parent: HWND,
    pub insert_after: HWND,
    pub is_raised_desktop: bool,
}

pub fn find_wallpaper_host() -> Option<DesktopHost> {
    unsafe {
        let progman_cls = to_wide("Progman");
        let progman = FindWindowW(PCWSTR(progman_cls.as_ptr()), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }

        let mut _result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0x0000000D),
            LPARAM(0x00000001),
            SMTO_NORMAL,
            1000,
            Some(&mut _result),
        );

        let defview_cls = to_wide("SHELLDLL_DefView");
        let workerw_cls = to_wide("WorkerW");

        // Windows 11 24H2+ Raised Desktop: SHELLDLL_DefView lives directly under Progman.
        if let Ok(defview) = FindWindowExW(
            progman,
            HWND::default(),
            PCWSTR(defview_cls.as_ptr()),
            PCWSTR::null(),
        ) {
            if !defview.0.is_null() {
                if let Ok(child_workerw) = FindWindowExW(
                    progman,
                    HWND::default(),
                    PCWSTR(workerw_cls.as_ptr()),
                    PCWSTR::null(),
                ) {
                    if !child_workerw.0.is_null() {
                        let _ = ShowWindow(child_workerw, SW_SHOWNOACTIVATE);
                    }
                }
                return Some(DesktopHost {
                    parent: progman,
                    insert_after: defview,
                    is_raised_desktop: true,
                });
            }
        }

        // Classic Windows 10 / 11 (21H2-23H2): WorkerW sibling behind WorkerW hosting SHELLDLL_DefView.
        struct SearchState {
            defview_cls: Vec<u16>,
            workerw_cls: Vec<u16>,
            found_workerw: HWND,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let state = &mut *(lparam.0 as *mut SearchState);
            let mut cls_buf = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut cls_buf) as usize;
            if String::from_utf16_lossy(&cls_buf[..len]) != "WorkerW" {
                return BOOL(1);
            }

            if let Ok(defview) = FindWindowExW(
                hwnd,
                HWND::default(),
                PCWSTR(state.defview_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                if !defview.0.is_null() {
                    if let Ok(next_w) = FindWindowExW(
                        HWND::default(),
                        hwnd,
                        PCWSTR(state.workerw_cls.as_ptr()),
                        PCWSTR::null(),
                    ) {
                        if !next_w.0.is_null() {
                            state.found_workerw = next_w;
                            return BOOL(0);
                        }
                    }
                }
            }
            BOOL(1)
        }

        let mut state = SearchState {
            defview_cls,
            workerw_cls,
            found_workerw: HWND::default(),
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut state as *mut _ as isize));

        if !state.found_workerw.0.is_null() {
            let _ = ShowWindow(state.found_workerw, SW_SHOWNOACTIVATE);
            return Some(DesktopHost {
                parent: state.found_workerw,
                insert_after: HWND_TOP,
                is_raised_desktop: false,
            });
        }

        None
    }
}

pub fn attach_to_desktop(hwnd: HWND, host: DesktopHost, monitor: &MonitorInfo) -> Result<()> {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let new_style = (style & !WS_POPUP.0)
            | WS_CHILD.0
            | WS_VISIBLE.0
            | WS_CLIPSIBLINGS.0
            | WS_CLIPCHILDREN.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

        if host.is_raised_desktop {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (ex_style | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0) as isize,
            );
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }

        let _ = SetParent(hwnd, host.parent);

        let mut pts = [
            POINT {
                x: monitor.left,
                y: monitor.top,
            },
            POINT {
                x: monitor.left + monitor.width,
                y: monitor.top + monitor.height,
            },
        ];
        MapWindowPoints(HWND::default(), host.parent, &mut pts);

        SetWindowPos(
            hwnd,
            host.insert_after,
            pts[0].x,
            pts[0].y,
            pts[1].x - pts[0].x,
            pts[1].y - pts[0].y,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(())
    }
}

pub fn set_static_wallpaper(
    path: &Path,
    fit: FitMode,
    target_monitor: Option<&MonitorInfo>,
) -> Result<()> {
    let wide_path = to_wide(&path.to_string_lossy());
    let pos: DESKTOP_WALLPAPER_POSITION = match fit {
        FitMode::Fill => DWPOS_FILL,
        FitMode::Fit => DWPOS_FIT,
        FitMode::Stretch => DWPOS_STRETCH,
    };

    unsafe {
        if let Ok(dw) =
            CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
        {
            let _ = dw.SetPosition(pos);

            if let Some(mon) = target_monitor {
                if let Ok(count) = dw.GetMonitorDevicePathCount() {
                    let target_rect = RECT {
                        left: mon.left,
                        top: mon.top,
                        right: mon.left + mon.width,
                        bottom: mon.top + mon.height,
                    };
                    for idx in 0..count {
                        if let Ok(dev_id) = dw.GetMonitorDevicePathAt(idx) {
                            let matched = dw
                                .GetMonitorRECT(PCWSTR(dev_id.0))
                                .map(|r| {
                                    r.left == target_rect.left
                                        && r.top == target_rect.top
                                        && r.right == target_rect.right
                                        && r.bottom == target_rect.bottom
                                })
                                .unwrap_or(false);
                            if matched {
                                let res =
                                    dw.SetWallpaper(PCWSTR(dev_id.0), PCWSTR(wide_path.as_ptr()));
                                CoTaskMemFree(Some(dev_id.0 as *const _));
                                res?;
                                return Ok(());
                            }
                            CoTaskMemFree(Some(dev_id.0 as *const _));
                        }
                    }
                }
            }

            dw.SetWallpaper(PCWSTR::null(), PCWSTR(wide_path.as_ptr()))?;
            return Ok(());
        }

        let _ = PWSTR::null();
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide_path.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )?;
        Ok(())
    }
}

pub fn is_on_battery() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            return status.ACLineStatus == 0 || status.SystemStatusFlag == 1;
        }
        false
    }
}

pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        if let Ok(qstate) = SHQueryUserNotificationState() {
            if qstate == QUNS_RUNNING_D3D_FULL_SCREEN
                || qstate == QUNS_PRESENTATION_MODE
                || qstate == QUNS_BUSY
            {
                return true;
            }
        }

        let fg: HWND = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        let mut fg_pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid == GetCurrentProcessId() {
            return false;
        }

        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            fg,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }

        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut cls_buf) as usize;
        let cls = String::from_utf16_lossy(&cls_buf[..len]);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
        ) {
            return false;
        }

        let mut win_rect = RECT::default();
        let got_rect = DwmGetWindowAttribute(
            fg,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut win_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            || GetWindowRect(fg, &mut win_rect).is_ok();

        if !got_rect {
            return false;
        }

        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }

        let mr = mi.rcMonitor;
        win_rect.left <= mr.left + 2
            && win_rect.top <= mr.top + 2
            && win_rect.right >= mr.right - 2
            && win_rect.bottom >= mr.bottom - 2
    }
}

pub fn is_startup_enabled() -> bool {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let name = to_wide(VALUE_NAME);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut size: u32 = 0;
        let exists = RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_startup_enabled(enabled: bool) -> Result<()> {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let name = to_wide(VALUE_NAME);
        let old_name = to_wide("Aurapaper");
        let old_display_name = to_wide("Aura Paper");
        let old_boom_name = to_wide("Boom Live Wallpaper Studio");
        let mut hkey = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .ok()?;

        let _ = RegDeleteValueW(hkey, PCWSTR(old_name.as_ptr()));
        let _ = RegDeleteValueW(hkey, PCWSTR(old_display_name.as_ptr()));
        let _ = RegDeleteValueW(hkey, PCWSTR(old_boom_name.as_ptr()));
        let res = if enabled {
            let exe = std::env::current_exe()?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let wide = to_wide(&cmd);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes)).ok()
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        Ok(res?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::INVALID_HANDLE_VALUE;

    #[test]
    fn owned_handle_rejects_null_and_invalid_and_closes_valid_event() {
        assert!(OwnedHandle::new(HANDLE::default()).is_none());
        assert!(OwnedHandle::new(INVALID_HANDLE_VALUE).is_none());

        let event = unsafe {
            windows::Win32::System::Threading::CreateEventW(None, false, false, PCWSTR::null())
                .expect("CreateEventW failed")
        };
        let owned = OwnedHandle::new(event).expect("expected valid event handle");
        assert_eq!(owned.raw(), event);
        drop(owned);
    }
}
