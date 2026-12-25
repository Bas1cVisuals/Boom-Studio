use crate::config::AppConfig;
use crate::updater::verify::verify_file_sha256_and_size;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallMode {
    WindowsInstaller,
    WindowsPortable,
    LinuxPackage,
    LinuxPortableUser,
    MacOsUnsignedBundle,
    Other,
}

impl InstallMode {
    pub fn label(self) -> &'static str {
        match self {
            InstallMode::WindowsInstaller => "Windows Installer (Inno Setup)",
            InstallMode::WindowsPortable => "Windows Portable",
            InstallMode::LinuxPackage => "Linux Package-Managed",
            InstallMode::LinuxPortableUser => "Linux Portable (User-Writable)",
            InstallMode::MacOsUnsignedBundle => "macOS App Bundle (Unsigned)",
            InstallMode::Other => "Desktop Build",
        }
    }

    pub fn can_auto_install(self) -> bool {
        matches!(
            self,
            InstallMode::WindowsInstaller
                | InstallMode::WindowsPortable
                | InstallMode::LinuxPortableUser
        )
    }
}

pub fn detect_install_mode_from(
    os: &str,
    exe_path: &Path,
    has_windows_uninstaller: bool,
    dir_writable: bool,
) -> InstallMode {
    match os {
        "windows" => {
            if has_windows_uninstaller {
                InstallMode::WindowsInstaller
            } else {
                InstallMode::WindowsPortable
            }
        }
        "linux" => {
            let p_str = exe_path.to_string_lossy();
            let system_prefix = p_str.starts_with("/usr/")
                || p_str.starts_with("/opt/")
                || p_str.starts_with("/bin/")
                || p_str.starts_with("/sbin/")
                || p_str.starts_with("/lib/");
            if system_prefix || !dir_writable {
                InstallMode::LinuxPackage
            } else {
                InstallMode::LinuxPortableUser
            }
        }
        "macos" => InstallMode::MacOsUnsignedBundle,
        _ => InstallMode::Other,
    }
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".aurapaper_write_test_{}", std::process::id()));
    match fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(probe);
            true
        }
        Err(_) => false,
    }
}

pub fn detect_install_mode() -> InstallMode {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let parent = exe_path.parent().unwrap_or_else(|| Path::new("."));

    #[cfg(target_os = "windows")]
    {
        let has_unins = parent.join("unins000.exe").exists();
        detect_install_mode_from("windows", &exe_path, has_unins, is_dir_writable(parent))
    }

    #[cfg(target_os = "linux")]
    {
        detect_install_mode_from("linux", &exe_path, false, is_dir_writable(parent))
    }

    #[cfg(target_os = "macos")]
    {
        detect_install_mode_from("macos", &exe_path, false, is_dir_writable(parent))
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        detect_install_mode_from("other", &exe_path, false, is_dir_writable(parent))
    }
}

pub fn replace_portable_with_backup(
    staged_path: &Path,
    target_path: &Path,
    backup_path: &Path,
) -> Result<(), String> {
    if !staged_path.is_file() {
        return Err("Verified update executable is missing".to_string());
    }
    if backup_path.exists() {
        let _ = fs::remove_file(backup_path);
    }

    let had_existing = target_path.exists();
    if had_existing {
        fs::rename(target_path, backup_path)
            .map_err(|e| format!("Failed backing up existing executable: {e}"))?;
    }

    if let Err(e) = fs::copy(staged_path, target_path) {
        if had_existing && backup_path.exists() {
            let _ = fs::rename(backup_path, target_path);
        }
        return Err(format!(
            "Failed copying verified executable into place: {e}"
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(target_path, fs::Permissions::from_mode(0o755));
    }

    Ok(())
}

pub fn rollback_portable_backup(target_path: &Path, backup_path: &Path) -> Result<(), String> {
    if !backup_path.exists() {
        return Err("No backup executable available for rollback".to_string());
    }
    if target_path.exists() {
        let _ = fs::remove_file(target_path);
    }
    fs::rename(backup_path, target_path)
        .map_err(|e| format!("Failed restoring backup executable: {e}"))
}

pub fn cleanup_stale_update_artifacts() {
    let helper = AppConfig::data_dir()
        .join("updates")
        .join("aurapaper-update-helper.exe");
    let _ = fs::remove_file(helper);

    if let Ok(exe) = std::env::current_exe() {
        let bak = exe.with_extension("exe.bak");
        let _ = fs::remove_file(bak);
    }
}

pub fn prepare_and_launch_verified_update(
    mode: InstallMode,
    staged_path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<InstallActionOutcome, String> {
    verify_file_sha256_and_size(staged_path, expected_sha256, expected_size)?;

    match mode {
        InstallMode::WindowsInstaller => {
            let current_exe = std::env::current_exe()
                .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
            let helper_path = AppConfig::data_dir()
                .join("updates")
                .join("aurapaper-update-helper.exe");
            fs::copy(&current_exe, &helper_path)
                .map_err(|e| format!("Failed preparing update helper: {e}"))?;

            Command::new(&helper_path)
                .arg("--apply-installer-update")
                .arg(std::process::id().to_string())
                .arg(staged_path)
                .arg(&current_exe)
                .spawn()
                .map_err(|e| format!("Failed launching installer handoff: {e}"))?;

            Ok(InstallActionOutcome::ExitForRestart)
        }
        InstallMode::WindowsPortable => {
            let current_exe = std::env::current_exe()
                .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
            let helper_path = AppConfig::data_dir()
                .join("updates")
                .join("aurapaper-update-helper.exe");
            fs::copy(staged_path, &helper_path)
                .map_err(|e| format!("Failed preparing portable update helper: {e}"))?;

            Command::new(&helper_path)
                .arg("--apply-portable-update")
                .arg(std::process::id().to_string())
                .arg(staged_path)
                .arg(&current_exe)
                .spawn()
                .map_err(|e| format!("Failed launching portable update helper: {e}"))?;

            Ok(InstallActionOutcome::ExitForRestart)
        }
        InstallMode::LinuxPortableUser => {
            if staged_path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("gz") || ext.eq_ignore_ascii_case("tgz")
                })
            {
                reveal_download_folder(staged_path);
                return Ok(InstallActionOutcome::ManualActionOpened(
                    "Verified tarball downloaded cleanly. Extract the updated 'aurapaper' binary over your portable installation."
                        .to_string(),
                ));
            }
            let current_exe = std::env::current_exe()
                .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
            let backup = current_exe.with_extension("bak");
            replace_portable_with_backup(staged_path, &current_exe, &backup)?;
            if let Err(e) = Command::new(&current_exe).spawn() {
                let _ = rollback_portable_backup(&current_exe, &backup);
                return Err(format!("Failed restarting updated executable: {e}"));
            }
            Ok(InstallActionOutcome::ExitForRestart)
        }
        InstallMode::LinuxPackage => {
            reveal_download_folder(staged_path);
            Ok(InstallActionOutcome::ManualActionOpened(
                "System package installations are not overwritten automatically. Opened the verified .deb package location."
                    .to_string(),
            ))
        }
        InstallMode::MacOsUnsignedBundle | InstallMode::Other => {
            reveal_download_folder(staged_path);
            Ok(InstallActionOutcome::ManualActionOpened(
                "Unsigned macOS builds require manual DMG installation to respect Gatekeeper. Opened verified DMG folder."
                    .to_string(),
            ))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallActionOutcome {
    ExitForRestart,
    ManualActionOpened(String),
}

fn reveal_download_folder(file_path: &Path) {
    let folder = file_path.parent().unwrap_or_else(|| Path::new("."));
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(folder).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(folder).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(folder).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = folder;
    }
}

/// Runs detached update helper CLI modes if invoked with `--apply-portable-update` or
/// `--apply-installer-update`, returning `Some(exit_code)` so the main GUI never launches.
pub fn run_update_helper_cli_if_requested() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 5 && args[1] == "--apply-portable-update" {
        let old_pid: u32 = args[2].parse().unwrap_or(0);
        let staged = Path::new(&args[3]);
        let target = Path::new(&args[4]);
        let backup = target.with_extension("exe.bak");

        wait_for_process_exit(old_pid);

        if replace_portable_with_backup(staged, target, &backup).is_err() {
            return Some(1);
        }

        match Command::new(target).spawn() {
            Ok(mut child) => {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                if let Ok(Some(status)) = child.try_wait() {
                    if !status.success() {
                        let _ = rollback_portable_backup(target, &backup);
                        let _ = Command::new(target).spawn();
                        return Some(1);
                    }
                }
                let _ = fs::remove_file(staged);
                Some(0)
            }
            Err(_) => {
                let _ = rollback_portable_backup(target, &backup);
                let _ = Command::new(target).spawn();
                Some(1)
            }
        }
    } else if args.len() == 5 && args[1] == "--apply-installer-update" {
        let old_pid: u32 = args[2].parse().unwrap_or(0);
        let installer = Path::new(&args[3]);
        let target_exe = Path::new(&args[4]);

        wait_for_process_exit(old_pid);

        // Inno Setup script (aurapaper.iss) sets `skipifsilent` on `[Run]`,
        // so the helper waits for silent setup exit and relaunches the app explicitly.
        let status = Command::new(installer)
            .args(["/SP-", "/SILENT", "/CLOSEAPPLICATIONS", "/SUPPRESSMSGBOXES"])
            .status();

        let _ = fs::remove_file(installer);
        let _ = Command::new(target_exe).spawn();
        match status {
            Ok(st) if st.success() => Some(0),
            _ => Some(1),
        }
    } else {
        None
    }
}

fn wait_for_process_exit(pid: u32) {
    if pid == 0 {
        std::thread::sleep(std::time::Duration::from_millis(400));
        return;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, 15_000);
            let _ = CloseHandle(handle);
        } else {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_installation_modes_across_platforms() {
        assert_eq!(
            detect_install_mode_from(
                "windows",
                Path::new(r"C:\Program Files\Aura Paper\aurapaper.exe"),
                true,
                false
            ),
            InstallMode::WindowsInstaller
        );
        assert_eq!(
            detect_install_mode_from(
                "windows",
                Path::new(r"D:\Portable\aurapaper.exe"),
                false,
                true
            ),
            InstallMode::WindowsPortable
        );
        assert_eq!(
            detect_install_mode_from("linux", Path::new("/usr/bin/aurapaper"), false, false),
            InstallMode::LinuxPackage
        );
        assert_eq!(
            detect_install_mode_from(
                "linux",
                Path::new("/home/user/.local/bin/aurapaper"),
                false,
                true
            ),
            InstallMode::LinuxPortableUser
        );
        assert_eq!(
            detect_install_mode_from(
                "macos",
                Path::new("/Applications/Aura Paper.app/Contents/MacOS/aurapaper"),
                false,
                true
            ),
            InstallMode::MacOsUnsignedBundle
        );
    }

    #[test]
    fn portable_replace_and_rollback_preserve_working_executable() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aurapaper_replace_{now}"));
        fs::create_dir_all(&dir).unwrap();

        let staged = dir.join("staged.exe");
        let target = dir.join("aurapaper.exe");
        let backup = dir.join("aurapaper.exe.bak");

        fs::write(&target, b"old-v0.1.0-binary").unwrap();
        fs::write(&staged, b"new-v0.2.0-binary").unwrap();

        replace_portable_with_backup(&staged, &target, &backup).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new-v0.2.0-binary");
        assert_eq!(fs::read(&backup).unwrap(), b"old-v0.1.0-binary");

        rollback_portable_backup(&target, &backup).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"old-v0.1.0-binary");
        assert!(!backup.exists());

        // Attempting replacement from a missing staged file leaves existing binary untouched
        let missing_staged = dir.join("missing.exe");
        assert!(replace_portable_with_backup(&missing_staged, &target, &backup).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old-v0.1.0-binary");

        let _ = fs::remove_dir_all(&dir);
    }
}
