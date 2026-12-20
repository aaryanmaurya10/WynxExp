use std::ffi::OsStr;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio_util::sync::CancellationToken;

use crate::direct_io::unique_dest_path;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    TarGz,
    TarZst,
    TarXz,
    TarBz2,
    Tar,
}

impl ArchiveFormat {
    pub const ALL: [Self; 7] = [
        Self::Zip,
        Self::SevenZ,
        Self::TarGz,
        Self::TarZst,
        Self::TarXz,
        Self::TarBz2,
        Self::Tar,
    ];

    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::TarGz => "tar.gz",
            Self::TarZst => "tar.zst",
            Self::TarXz => "tar.xz",
            Self::TarBz2 => "tar.bz2",
            Self::Tar => "tar",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::SevenZ => ".7z",
            Self::TarGz => ".tar.gz",
            Self::TarZst => ".tar.zst",
            Self::TarXz => ".tar.xz",
            Self::TarBz2 => ".tar.bz2",
            Self::Tar => ".tar",
        }
    }
}

#[must_use]
pub fn is_archive_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    const EXTS: [&str; 15] = [
        ".zip", ".7z", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz",
        ".tar.zst", ".tzst", ".rar", ".iso", ".cab", ".gz",
    ];
    EXTS.iter().any(|ext| name.ends_with(ext))
}

#[must_use]
pub fn archive_stem(path: &Path) -> String {
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Extracted");
    let lower = fname.to_ascii_lowercase();
    for compound in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"] {
        if lower.ends_with(compound) && fname.len() > compound.len() {
            return fname[..fname.len() - compound.len()].to_string();
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Extracted")
        .to_string()
}

#[must_use]
pub fn default_archive_name(sources: &[PathBuf]) -> String {
    if sources.len() == 1 {
        let p = &sources[0];
        if p.is_dir() {
            p.file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        } else {
            p.file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        }
    } else {
        "Archive".to_string()
    }
}

/// Compresses `sources` into `dest_archive` using Windows `bsdtar` (`libarchive`).
pub fn compress_items(
    sources: &[PathBuf],
    dest_archive: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    if sources.is_empty() {
        anyhow::bail!("no source items selected for compression");
    }
    if let Some(parent) = dest_archive.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let mut cmd = Command::new("tar.exe");
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let is_plain_tar = dest_archive
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tar"));
    if !is_plain_tar {
        cmd.arg("-a");
    }
    cmd.arg("-cf").arg(dest_archive);

    for src in sources {
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let name = src
            .file_name()
            .context("source path missing file name")?;
        cmd.arg("-C").arg(parent).arg(name);
    }

    let mut child = cmd.spawn().context("failed to launch Windows tar.exe")?;
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(dest_archive);
            anyhow::bail!("operation cancelled");
        }
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            let out = child.wait_with_output()?;
            let err_txt = String::from_utf8_lossy(&out.stderr);
            let _ = fs::remove_file(dest_archive);
            anyhow::bail!("compress failed ({status}): {}", err_txt.trim());
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}

/// Expands `archive_path` into `dest_dir` (optionally inside a dedicated subfolder).
/// Returns the created subfolder path if `into_subfolder` is `true`.
pub fn expand_archive(
    archive_path: &Path,
    dest_dir: &Path,
    into_subfolder: bool,
    cancel: &CancellationToken,
) -> Result<Option<PathBuf>> {
    let target_dir = if into_subfolder {
        let stem = archive_stem(archive_path);
        let sub = unique_dest_path(dest_dir, OsStr::new(&stem));
        fs::create_dir_all(&sub)?;
        sub
    } else {
        fs::create_dir_all(dest_dir)?;
        dest_dir.to_path_buf()
    };

    let mut child = Command::new("tar.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(&target_dir)
        .spawn()
        .context("failed to launch Windows tar.exe")?;

    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("operation cancelled");
        }
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(into_subfolder.then_some(target_dir));
            }
            let out = child.wait_with_output()?;
            let err_txt = String::from_utf8_lossy(&out.stderr);
            anyhow::bail!("expand failed ({status}): {}", err_txt.trim());
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_and_expand_roundtrip_multiple_formats() {
        let tmp = std::env::temp_dir().join(format!("wynx_arch_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src_file = tmp.join("sample.txt");
        fs::write(&src_file, b"hello liquid glass archive").unwrap();
        let cancel = CancellationToken::new();

        for fmt in [ArchiveFormat::Zip, ArchiveFormat::TarGz, ArchiveFormat::SevenZ] {
            let archive = tmp.join(format!("pack.{}", fmt.extension()));
            compress_items(&[src_file.clone()], &archive, &cancel).unwrap();
            assert!(archive.exists());
            assert!(is_archive_path(&archive));

            let out_dir = tmp.join(format!("out_{}", fmt.extension().replace('.', "_")));
            let sub = expand_archive(&archive, &out_dir, true, &cancel)
                .unwrap()
                .unwrap();
            assert_eq!(
                fs::read_to_string(sub.join("sample.txt")).unwrap(),
                "hello liquid glass archive"
            );
        }
        assert_eq!(archive_stem(Path::new("C:\\foo\\demo.tar.gz")), "demo");
        let _ = fs::remove_dir_all(&tmp);
    }
}
