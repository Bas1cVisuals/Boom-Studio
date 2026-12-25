use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/ui/boom.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("src").join("ui").join("boom.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let rc_path = out_dir.join("boom_studio.rc");
    let res_path = out_dir.join("boom_studio.res");

    let rc_content = format!(
        r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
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
      VALUE "CompanyName", "Boom Studio"
      VALUE "FileDescription", "Boom Live Wallpaper Studio — Lightweight Multi-Monitor Wallpaper Engine"
      VALUE "FileVersion", "1.0.0.0"
      VALUE "InternalName", "boom-studio"
      VALUE "OriginalFilename", "Boom Studio.exe"
      VALUE "ProductName", "Boom Live Wallpaper Studio"
      VALUE "ProductVersion", "1.0.0.0"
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

    let status = Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status();

    if let Ok(st) = status {
        if st.success() && res_path.exists() {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
    }
}
