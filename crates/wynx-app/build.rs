#[path = "../wynx-ui/src/brand_logo.rs"]
mod brand_logo;
#[path = "../wynx-ui/src/brand_ico.rs"]
mod brand_ico;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../wynx-ui/src/brand_logo.rs");
    println!("cargo:rerun-if-changed=../wynx-ui/src/brand_ico.rs");
    println!("cargo:rerun-if-changed=../../Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".to_string());
    let ver_major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "1".to_string());
    let ver_minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".to_string());
    let ver_patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".to_string());
    let ver_quad_dot = format!("{ver_major}.{ver_minor}.{ver_patch}.0");
    let ver_quad_comma = format!("{ver_major},{ver_minor},{ver_patch},0");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let (_, _, rgba) = brand_logo::build_wynx_brand_logo_rgba();
    let ico_bytes = brand_ico::encode_rgba256_to_ico(&rgba);

    let ico_path = out_dir.join("wynxexp.ico");
    fs::write(&ico_path, &ico_bytes).expect("failed to write wynxexp.ico");

    let rc_path = out_dir.join("wynxexp.rc");
    let rc_content = format!(
        r#"1 ICON "wynxexp.ico"
1 VERSIONINFO
FILEVERSION {ver_quad_comma}
PRODUCTVERSION {ver_quad_comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Aaryan Maurya (@aaryanmaurya10)\0"
      VALUE "Comments", "WynxExp by Aaryan Maurya - https://github.com/aaryanmaurya10/WynxExp\0"
      VALUE "FileDescription", "WynxExp - Liquid Glass Windows File Explorer (by Aaryan Maurya)\0"
      VALUE "FileVersion", "{ver_quad_dot}\0"
      VALUE "InternalName", "WynxExp.exe\0"
      VALUE "LegalCopyright", "Copyright (C) 2026 Aaryan Maurya (@aaryanmaurya10)\0"
      VALUE "OriginalFilename", "WynxExp.exe\0"
      VALUE "ProductName", "WynxExp\0"
      VALUE "ProductVersion", "{pkg_ver}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    fs::write(&rc_path, rc_content).expect("failed to write wynxexp.rc");

    let obj_path = out_dir.join("wynxexp_res.o");
    let windres = ["windres", r"C:\ProgramData\mingw64\mingw64\bin\windres.exe"]
        .into_iter()
        .find(|cand| Command::new(cand).arg("--version").output().is_ok());

    if let Some(exe) = windres {
        let status = Command::new(exe)
            .current_dir(&out_dir)
            .args(["-O", "coff", "-i", "wynxexp.rc", "-o", "wynxexp_res.o"])
            .status()
            .expect("failed to invoke windres");
        assert!(status.success(), "windres failed with status {status}");
        println!("cargo:rustc-link-arg-bin=WynxExp={}", obj_path.display());
    } else {
        println!("cargo:warning=windres not found; Windows .exe icon/version resources skipped");
    }
}
