use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct MonitorInfo {
    pub id: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    None,
    Manual,
    Fullscreen,
    Battery,
    SessionLocked,
    Suspended,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickOutcome {
    Idle,
    Presented,
    Skipped,
    MediaError(u32),
    DeviceLost(i32),
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub enum PlatformEvent {
    OpenUi,
    TogglePause,
    ToggleMute,
    ToggleStartup,
    Quit,
    FrameTick,
    WatcherTick,
    SessionLocked(bool),
    PowerSuspend,
    PowerResume,
    TaskbarCreated,
    DisplayChanged,
    VolumeSaveTick,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub struct TrayStateSnapshot {
    pub paused: bool,
    pub muted: bool,
    pub startup: bool,
    pub has_live: bool,
}

#[cfg(target_os = "windows")]
mod windows_backend;
#[cfg(target_os = "windows")]
pub use windows_backend::*;

#[cfg(target_os = "linux")]
mod linux_backend;
#[cfg(target_os = "linux")]
pub use linux_backend::*;

#[cfg(target_os = "macos")]
mod macos_backend;
#[cfg(target_os = "macos")]
pub use macos_backend::*;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod fallback_backend;
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub use fallback_backend::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub os: &'static str,
    pub os_label: &'static str,
    pub engine_label: &'static str,
    pub supports_live: bool,
    pub supports_startup: bool,
    pub supports_tray: bool,
    pub supports_per_monitor: bool,
    pub supports_fullscreen_pause: bool,
    pub supports_battery_pause: bool,
    pub supports_eco_fps: bool,
}

impl serde::Serialize for PlatformCapabilities {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut st = serializer.serialize_struct("PlatformCapabilities", 10)?;
        st.serialize_field("os", &self.os)?;
        st.serialize_field("os_label", &self.os_label)?;
        st.serialize_field("engine_label", &self.engine_label)?;
        st.serialize_field("supports_live", &self.supports_live)?;
        st.serialize_field("supports_startup", &self.supports_startup)?;
        st.serialize_field("supports_tray", &self.supports_tray)?;
        st.serialize_field("supports_per_monitor", &self.supports_per_monitor)?;
        st.serialize_field("supports_fullscreen_pause", &self.supports_fullscreen_pause)?;
        st.serialize_field("supports_battery_pause", &self.supports_battery_pause)?;
        st.serialize_field("supports_eco_fps", &self.supports_eco_fps)?;
        st.end()
    }
}

pub fn platform_capabilities_for_os(os: &str) -> PlatformCapabilities {
    match os {
        "windows" => PlatformCapabilities {
            os: "windows",
            os_label: "Windows",
            engine_label: "Direct3D 11 & Media Foundation",
            supports_live: true,
            supports_startup: true,
            supports_tray: true,
            supports_per_monitor: true,
            supports_fullscreen_pause: true,
            supports_battery_pause: true,
            supports_eco_fps: true,
        },
        "linux" => PlatformCapabilities {
            os: "linux",
            os_label: "Linux",
            engine_label: "X11 / wlroots (experimental, external mpv)",
            supports_live: true,
            supports_startup: true,
            supports_tray: false,
            supports_per_monitor: false,
            supports_fullscreen_pause: false,
            supports_battery_pause: true,
            supports_eco_fps: false,
        },
        "macos" => PlatformCapabilities {
            os: "macos",
            os_label: "macOS",
            engine_label: "macOS Desktop",
            supports_live: false,
            supports_startup: false,
            supports_tray: false,
            supports_per_monitor: false,
            supports_fullscreen_pause: false,
            supports_battery_pause: true,
            supports_eco_fps: false,
        },
        _ => PlatformCapabilities {
            os: "other",
            os_label: "Desktop",
            engine_label: "Native Desktop",
            supports_live: false,
            supports_startup: false,
            supports_tray: false,
            supports_per_monitor: false,
            supports_fullscreen_pause: false,
            supports_battery_pause: false,
            supports_eco_fps: false,
        },
    }
}

pub fn platform_capabilities() -> PlatformCapabilities {
    #[cfg(target_os = "windows")]
    {
        platform_capabilities_for_os("windows")
    }
    #[cfg(target_os = "linux")]
    {
        platform_capabilities_for_os("linux")
    }
    #[cfg(target_os = "macos")]
    {
        platform_capabilities_for_os("macos")
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        platform_capabilities_for_os("other")
    }
}

pub fn is_safe_external_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
    {
        return false;
    }
    // Disallow control characters, whitespace, or shell metacharacters.
    !trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|' | '^' | '\\')
    })
}

pub fn open_external_url(url: &str) {
    if !is_safe_external_https_url(url) {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

pub fn is_aurapaper_process_label(label: &str) -> bool {
    let trimmed = label.trim().trim_matches('\0');
    !trimmed.is_empty() && trimmed.to_ascii_lowercase().contains("aurapaper")
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn proc_pid_is_aurapaper(pid: u32, proc_root: &Path) -> bool {
    let pid_dir = proc_root.join(pid.to_string());
    if !pid_dir.exists() {
        return false;
    }
    if let Ok(comm) = std::fs::read_to_string(pid_dir.join("comm")) {
        if is_aurapaper_process_label(&comm) {
            return true;
        }
    }
    if let Ok(cmdline) = std::fs::read(pid_dir.join("cmdline")) {
        let first_arg = cmdline
            .split(|&b| b == 0)
            .next()
            .map(|s| String::from_utf8_lossy(s))
            .unwrap_or_default();
        return is_aurapaper_process_label(&first_arg);
    }
    false
}

pub fn thumb_cache_path(source_path: &std::path::Path) -> Option<PathBuf> {
    let thumbs_dir = crate::config::AppConfig::thumbs_dir();
    if std::fs::create_dir_all(&thumbs_dir).is_err() {
        return None;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in source_path.to_string_lossy().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(thumbs_dir.join(format!("thumb_{:016x}.jpg", hash)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_external_https_urls_strictly() {
        assert!(is_safe_external_https_url(
            "https://github.com/Bas1cVisuals/AuraPaper"
        ));
        assert!(!is_safe_external_https_url("http://example.com"));
        assert!(!is_safe_external_https_url("file:///C:/Windows/System32"));
        assert!(!is_safe_external_https_url("javascript:alert(1)"));
        assert!(!is_safe_external_https_url("https://user@evil.com"));
        assert!(!is_safe_external_https_url("https://evil.com/\"bad"));
        assert!(!is_safe_external_https_url("https://evil.com;calc/"));
    }

    #[test]
    fn reports_accurate_platform_capabilities() {
        let caps = platform_capabilities();
        assert!(!caps.os.is_empty());
        assert!(!caps.os_label.is_empty());
        assert!(!caps.engine_label.is_empty());
        #[cfg(target_os = "windows")]
        assert!(
            caps.supports_live
                && caps.supports_startup
                && caps.supports_tray
                && caps.supports_per_monitor
                && caps.supports_fullscreen_pause
        );

        let win = platform_capabilities_for_os("windows");
        assert!(win.supports_tray && win.supports_per_monitor && win.supports_eco_fps);

        let linux = platform_capabilities_for_os("linux");
        assert!(linux.supports_live && linux.supports_startup && linux.supports_battery_pause);
        assert!(
            !linux.supports_tray
                && !linux.supports_per_monitor
                && !linux.supports_fullscreen_pause
                && !linux.supports_eco_fps
        );

        let macos = platform_capabilities_for_os("macos");
        assert!(!macos.supports_live && !macos.supports_startup && !macos.supports_tray);
        assert!(macos.supports_battery_pause);

        let other = platform_capabilities_for_os("freebsd");
        assert!(!other.supports_live && !other.supports_startup && !other.supports_tray);
    }

    #[test]
    fn proc_pid_lock_verification_distinguishes_aurapaper_from_unrelated_pids() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let proc_root = std::env::temp_dir().join(format!("aurapaper_proc_test_{now}"));
        let match_dir = proc_root.join("1234");
        let stale_dir = proc_root.join("5678");
        let cmdline_dir = proc_root.join("9012");
        std::fs::create_dir_all(&match_dir).unwrap();
        std::fs::create_dir_all(&stale_dir).unwrap();
        std::fs::create_dir_all(&cmdline_dir).unwrap();

        std::fs::write(match_dir.join("comm"), "aurapaper\n").unwrap();
        std::fs::write(stale_dir.join("comm"), "bash\n").unwrap();
        std::fs::write(
            cmdline_dir.join("cmdline"),
            b"/usr/local/bin/aurapaper\0--minimized\0",
        )
        .unwrap();

        assert!(proc_pid_is_aurapaper(1234, &proc_root));
        assert!(!proc_pid_is_aurapaper(5678, &proc_root));
        assert!(proc_pid_is_aurapaper(9012, &proc_root));
        assert!(!proc_pid_is_aurapaper(99999, &proc_root));

        let _ = std::fs::remove_dir_all(&proc_root);
    }
}
