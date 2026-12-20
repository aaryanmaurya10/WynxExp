#[path = "../wynx-ui/src/brand_logo.rs"]
mod brand_logo;
#[path = "../wynx-ui/src/brand_ico.rs"]
mod brand_ico;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_payload)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../wynx-ui/src/brand_logo.rs");
    println!("cargo:rerun-if-changed=../wynx-ui/src/brand_ico.rs");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    println!("cargo:rerun-if-env-changed=WYNX_RELEASE_PAYLOAD");

    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".to_string());
    let ver_major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "1".to_string());
    let ver_minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".to_string());
    let ver_patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".to_string());
    let ver_quad_dot = format!("{ver_major}.{ver_minor}.{ver_patch}.0");
    let ver_quad_comma = format!("{ver_major},{ver_minor},{ver_patch},0");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let payload_dst = out_dir.join("payload.tar.zst");

    if let Some(payload_src) = env::var_os("WYNX_RELEASE_PAYLOAD") {
        let src = PathBuf::from(&payload_src);
        println!("cargo:rerun-if-changed={}", src.display());
        if src.is_file() {
            fs::copy(&src, &payload_dst).expect("failed to copy WYNX_RELEASE_PAYLOAD");
            println!("cargo:rustc-cfg=has_embedded_payload");
        } else {
            fs::write(&payload_dst, b"").expect("failed to write empty payload placeholder");
        }
    } else {
        fs::write(&payload_dst, b"").expect("failed to write empty payload placeholder");
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let (_, _, rgba) = brand_logo::build_wynx_brand_logo_rgba();
    let ico_bytes = brand_ico::encode_rgba256_to_ico(&rgba);

    let ico_path = out_dir.join("wynxexp.ico");
    fs::write(&ico_path, &ico_bytes).expect("failed to write wynxexp.ico");

    let manifest_path = out_dir.join("wynxexp_setup.manifest");
    let manifest_content = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{ver_quad_dot}" processorArchitecture="*" name="AaryanMaurya.WynxExp.Setup" type="win32"/>
  <description>WynxExp v{pkg_ver} Setup Wizard by Aaryan Maurya (@aaryanmaurya10)</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#
    );
    fs::write(&manifest_path, manifest_content).expect("failed to write wynxexp_setup.manifest");

    let rc_path = out_dir.join("wynxexp_setup.rc");
    let rc_content = format!(
        r#"1 ICON "wynxexp.ico"
1 24 "wynxexp_setup.manifest"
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
      VALUE "Comments", "WynxExp Setup by Aaryan Maurya - https://github.com/aaryanmaurya10/WynxExp\0"
      VALUE "FileDescription", "WynxExp v{pkg_ver} Setup Wizard (by Aaryan Maurya)\0"
      VALUE "FileVersion", "{ver_quad_dot}\0"
      VALUE "InternalName", "WynxExpSetup.exe\0"
      VALUE "LegalCopyright", "Copyright (C) 2026 Aaryan Maurya (@aaryanmaurya10)\0"
      VALUE "OriginalFilename", "WynxExpSetup-v{pkg_ver}-win64.exe\0"
      VALUE "ProductName", "WynxExp Setup\0"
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
    fs::write(&rc_path, rc_content).expect("failed to write wynxexp_setup.rc");

    let obj_path = out_dir.join("wynxexp_setup_res.o");
    let windres = ["windres", r"C:\ProgramData\mingw64\mingw64\bin\windres.exe"]
        .into_iter()
        .find(|cand| Command::new(cand).arg("--version").output().is_ok());

    if let Some(exe) = windres {
        let status = Command::new(exe)
            .current_dir(&out_dir)
            .args([
                "-O",
                "coff",
                "-i",
                "wynxexp_setup.rc",
                "-o",
                "wynxexp_setup_res.o",
            ])
            .status()
            .expect("failed to invoke windres");
        assert!(status.success(), "windres failed with status {status}");
        println!(
            "cargo:rustc-link-arg-bin=WynxExpSetup={}",
            obj_path.display()
        );
    } else {
        println!("cargo:warning=windres not found; Windows setup icon/version resources skipped");
    }
}
