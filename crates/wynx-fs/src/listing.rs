use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use rayon::prelude::*;
use tracing::debug;
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch,
    FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
};
use windows::core::{HRESULT, PCWSTR};
use wynx_core::FileFlags;

use crate::types::{DirEntryItem, ListSort};

/// 100-nanosecond intervals between 1601-01-01 (Win32 FILETIME) and 1970-01-01 (Unix epoch).
const WINDOWS_TO_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                let _ = FindClose(self.0);
            }
        }
    }
}

/// Lists a directory using Win32 `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`)
/// so directories with 100,000+ entries enumerate rapidly without 8.3 short-name overhead.
pub fn list_directory_fast(dir: &Path, sort: ListSort) -> Result<Vec<DirEntryItem>> {
    if wynx_core::is_recycle_bin_path(dir) {
        return list_recycle_bin(sort);
    }
    let start = Instant::now();
    let mut pattern = dir.as_os_str().to_os_string();
    let dir_str = dir.to_string_lossy();
    if !dir_str.ends_with(['\\', '/']) {
        pattern.push("\\");
    }
    pattern.push("*");

    let mut wide: Vec<u16> = pattern
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // Ensure null termination even if pattern ended oddly.
    if wide.last() != Some(&0) {
        wide.push(0);
    }

    let mut find_data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(wide.as_ptr()),
            FindExInfoBasic,
            (&mut find_data as *mut WIN32_FIND_DATAW).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .with_context(|| format!("failed to list directory {}", dir.display()))?;

    let _guard = FindHandle(handle);
    let mut entries = Vec::with_capacity(256);

    loop {
        let name = utf16_z_to_string(&find_data.cFileName);
        if name != "." && name != ".." {
            let flags = FileFlags::from_win32_attrs(find_data.dwFileAttributes);
            let size = if flags.is_dir() {
                0
            } else {
                ((find_data.nFileSizeHigh as u64) << 32) | (find_data.nFileSizeLow as u64)
            };
            let modified_unix_ms = filetime_to_unix_ms(find_data.ftLastWriteTime);
            let ext = if flags.is_dir() {
                String::new()
            } else {
                Path::new(&name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default()
            };

            let mut full_path = PathBuf::with_capacity(dir.as_os_str().len() + name.len() + 2);
            full_path.push(dir);
            full_path.push(&name);

            entries.push(DirEntryItem {
                name,
                full_path,
                ext,
                flags,
                size,
                modified_unix_ms,
            });
        }

        match unsafe { FindNextFileW(handle, &mut find_data) } {
            Ok(()) => {}
            Err(err) if err.code() == HRESULT::from_win32(ERROR_NO_MORE_FILES.0) => break,
            Err(err) => return Err(err).context("FindNextFileW failed"),
        }
    }

    sort_entries(&mut entries, sort);
    debug!(
        dir = %dir.display(),
        count = entries.len(),
        elapsed_ms = start.elapsed().as_millis() as u64,
        "Enumerated directory"
    );
    Ok(entries)
}

/// Parallel directory entry sorting (folders-first for name/size/type; unified timeline for date).
pub fn sort_entries(entries: &mut [DirEntryItem], sort: ListSort) {
    entries.par_sort_unstable_by(|a, b| {
        if sort != ListSort::ModifiedDesc {
            let dir_ord = b.flags.is_dir().cmp(&a.flags.is_dir());
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
        }
        match sort {
            ListSort::NameAsc => cmp_ascii_ci(&a.name, &b.name),
            ListSort::NameDesc => cmp_ascii_ci(&b.name, &a.name),
            ListSort::SizeDesc => b.size.cmp(&a.size).then_with(|| cmp_ascii_ci(&a.name, &b.name)),
            ListSort::ModifiedDesc => b
                .modified_unix_ms
                .cmp(&a.modified_unix_ms)
                .then_with(|| cmp_ascii_ci(&a.name, &b.name)),
            ListSort::TypeAsc => a
                .ext
                .cmp(&b.ext)
                .then_with(|| cmp_ascii_ci(&a.name, &b.name)),
        }
    });
}

#[inline]
fn cmp_ascii_ci(a: &str, b: &str) -> std::cmp::Ordering {
    for (ca, cb) in a.bytes().zip(b.bytes()) {
        let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

#[inline]
fn filetime_to_unix_ms(ft: FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    (ticks.saturating_sub(WINDOWS_TO_UNIX_EPOCH_TICKS) / 10_000) as i64
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

struct RecycleInfo {
    orig_path: PathBuf,
    orig_size: u64,
    deleted_unix_ms: i64,
}

fn parse_recycle_info_bytes(bytes: &[u8]) -> Option<RecycleInfo> {
    if bytes.len() < 28 {
        return None;
    }
    let version = u64::from_le_bytes(bytes[0..8].try_into().ok()?);
    let orig_size = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
    let del_ticks = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    let deleted_unix_ms = (del_ticks.saturating_sub(WINDOWS_TO_UNIX_EPOCH_TICKS) / 10_000) as i64;

    let raw_utf16_bytes = if version >= 2 {
        let char_len = u32::from_le_bytes(bytes[24..28].try_into().ok()?) as usize;
        let end = (28 + char_len * 2).min(bytes.len());
        &bytes[28..end]
    } else {
        &bytes[24..]
    };

    let mut u16s = Vec::with_capacity(raw_utf16_bytes.len() / 2);
    for chunk in raw_utf16_bytes.chunks_exact(2) {
        let w = u16::from_le_bytes([chunk[0], chunk[1]]);
        if w == 0 {
            break;
        }
        u16s.push(w);
    }
    let path_str = String::from_utf16_lossy(&u16s);
    if path_str.is_empty() {
        return None;
    }
    Some(RecycleInfo {
        orig_path: PathBuf::from(path_str),
        orig_size,
        deleted_unix_ms,
    })
}

fn companion_recycle_info_path(r_path: &Path) -> Option<PathBuf> {
    let fname = r_path.file_name()?.to_str()?;
    let suffix = fname.strip_prefix("$R")?;
    Some(r_path.with_file_name(format!("$I{suffix}")))
}

fn list_recycle_bin(sort: ListSort) -> Result<Vec<DirEntryItem>> {
    let mut entries = Vec::new();
    for letter in b'C'..=b'Z' {
        let bin_root = PathBuf::from(format!("{}:\\$Recycle.Bin", letter as char));
        let Ok(sid_dirs) = std::fs::read_dir(&bin_root) else {
            continue;
        };
        for sid_entry in sid_dirs.flatten() {
            let sid_path = sid_entry.path();
            if !sid_path.is_dir() {
                continue;
            }
            let Ok(items) = std::fs::read_dir(&sid_path) else {
                continue;
            };
            for item in items.flatten() {
                let info_path = item.path();
                let Some(fname) = info_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some(suffix) = fname.strip_prefix("$I") else {
                    continue;
                };
                let r_path = sid_path.join(format!("$R{suffix}"));
                let Ok(meta) = std::fs::symlink_metadata(&r_path) else {
                    continue;
                };
                let Ok(bytes) = std::fs::read(&info_path) else {
                    continue;
                };
                let Some(info) = parse_recycle_info_bytes(&bytes) else {
                    continue;
                };
                let is_dir = meta.is_dir();
                let name = info
                    .orig_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| info.orig_path.display().to_string());
                let ext = if is_dir {
                    String::new()
                } else {
                    Path::new(&name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default()
                };
                let flags = if is_dir {
                    FileFlags::from_win32_attrs(0x10)
                } else {
                    FileFlags::from_win32_attrs(0)
                };
                entries.push(DirEntryItem {
                    name,
                    full_path: r_path,
                    ext,
                    flags,
                    size: if is_dir { 0 } else { info.orig_size },
                    modified_unix_ms: info.deleted_unix_ms,
                });
            }
        }
    }
    sort_entries(&mut entries, sort);
    Ok(entries)
}

/// Restores a Windows Recycle Bin item (`$R...` + `$I...`) back to its original path.
pub fn restore_recycled_item(r_path: &Path) -> Result<PathBuf> {
    let info_path = companion_recycle_info_path(r_path)
        .context("selected item is not a Recycle Bin entry")?;
    let bytes = std::fs::read(&info_path)
        .with_context(|| format!("failed to read {}", info_path.display()))?;
    let info = parse_recycle_info_bytes(&bytes).context("invalid Recycle Bin $I metadata")?;
    if let Some(parent) = info.orig_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let dest = if info.orig_path.exists() {
        let parent = info.orig_path.parent().unwrap_or_else(|| Path::new("C:\\"));
        let fname = info
            .orig_path
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("restored"));
        crate::direct_io::unique_dest_path(parent, fname)
    } else {
        info.orig_path
    };
    std::fs::rename(r_path, &dest)
        .with_context(|| format!("failed to restore to {}", dest.display()))?;
    let _ = std::fs::remove_file(&info_path);
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_by_date_interleaves_files_and_folders_by_mtime() {
        let mut items = vec![
            DirEntryItem {
                name: "old_folder".into(),
                full_path: PathBuf::from("C:\\old_folder"),
                ext: String::new(),
                flags: FileFlags(FileFlags::DIRECTORY),
                size: 0,
                modified_unix_ms: 1000,
            },
            DirEntryItem {
                name: "mid_file.txt".into(),
                full_path: PathBuf::from("C:\\mid_file.txt"),
                ext: "txt".into(),
                flags: FileFlags(0),
                size: 42,
                modified_unix_ms: 2000,
            },
            DirEntryItem {
                name: "newest_folder".into(),
                full_path: PathBuf::from("C:\\newest_folder"),
                ext: String::new(),
                flags: FileFlags(FileFlags::DIRECTORY),
                size: 0,
                modified_unix_ms: 3000,
            },
            DirEntryItem {
                name: "newer_file.rs".into(),
                full_path: PathBuf::from("C:\\newer_file.rs"),
                ext: "rs".into(),
                flags: FileFlags(0),
                size: 10,
                modified_unix_ms: 2500,
            },
        ];

        sort_entries(&mut items, ListSort::ModifiedDesc);
        let ordered: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            ordered,
            vec!["newest_folder", "newer_file.rs", "mid_file.txt", "old_folder"]
        );
    }
}
