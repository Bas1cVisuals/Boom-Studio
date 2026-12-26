use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> PathBuf {
    // 1. Check if rc.exe is already on PATH (e.g. inside Developer Command Prompt / vcvars).
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    // 2. Search standard Windows 10/11 SDK locations (fixes GitHub Actions windows-latest).
    let kits_bases = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    for base in kits_bases {
        let base_path = Path::new(base);
        if let Ok(entries) = fs::read_dir(base_path) {
            let mut versions: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            // Sort newest SDK version first.
            versions.sort();
            versions.reverse();
            for ver_dir in versions {
                for arch in ["x64", "x86", "arm64"] {
                    let candidate = ver_dir.join(arch).join("rc.exe");
                    if candidate.is_file() {
                        return candidate;
                    }
                }
            }
            // Fallback: bin/<arch>/rc.exe
            for arch in ["x64", "x86", "arm64"] {
                let candidate = base_path.join(arch).join("rc.exe");
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }

    PathBuf::from("rc.exe")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/ui/bloom.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("src").join("ui").join("bloom.ico");
    assert!(
        ico_path.is_file(),
        "Missing icon file: {}",
        ico_path.display()
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let rc_path = out_dir.join("bloom_studio.rc");
    let res_path = out_dir.join("bloom_studio.res");

    let rc_content = format!(
        r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION 2,0,0,0
PRODUCTVERSION 2,0,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Bloom Studio"
      VALUE "FileDescription", "Bloom Live Wallpaper Studio — Lightweight Multi-Monitor Wallpaper Engine"
      VALUE "FileVersion", "2.0.0.0"
      VALUE "InternalName", "bloom-studio"
      VALUE "OriginalFilename", "Bloom Studio.exe"
      VALUE "ProductName", "Bloom Live Wallpaper Studio"
      VALUE "ProductVersion", "2.0.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico_path.to_string_lossy().replace('\\', "\\\\")
    );
    fs::write(&rc_path, rc_content).expect("write rc file");

    let rc_exe = find_rc_exe();
    let status = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|e| panic!("Failed to run rc.exe ({}): {e}", rc_exe.display()));

    assert!(
        status.success() && res_path.is_file(),
        "rc.exe failed to compile Windows icon/version resource (status={status})"
    );
    println!("cargo:rustc-link-arg={}", res_path.display());
}
