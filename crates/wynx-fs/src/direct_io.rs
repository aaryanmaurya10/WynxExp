use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tokio_util::sync::CancellationToken;

/// 1 MiB I/O chunk size balances throughput with responsive progress & cancellation.
const COPY_CHUNK_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct TransferProgress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub items_done: usize,
    pub items_total: usize,
    pub speed_bps: f64,
    pub current_item: String,
}

#[derive(Debug, Clone)]
pub struct CopyMoveOutcome {
    pub created_paths: Vec<PathBuf>,
    pub moved_pairs: Vec<(PathBuf, PathBuf)>,
}

/// Computes total bytes and item count across files and directories prior to bulk transfer.
pub fn measure_sources(sources: &[PathBuf]) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut items = 0usize;
    let mut stack: Vec<PathBuf> = sources.to_vec();

    while let Some(path) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            items += 1;
            if let Ok(rd) = fs::read_dir(&path) {
                for entry in rd.flatten() {
                    stack.push(entry.path());
                }
            }
        } else {
            items += 1;
            bytes += meta.len();
        }
    }

    (bytes, items)
}

/// Resolves a non-colliding destination path if `candidate` already exists (e.g. `name (2).ext`).
#[must_use]
pub fn unique_dest_path(dest_dir: &Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let candidate = dest_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("item");
    let ext = path.extension().and_then(|e| e.to_str());

    for n in 2..=9999 {
        let next_name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let next = dest_dir.join(next_name);
        if !next.exists() {
            return next;
        }
    }
    candidate
}

/// Executes a non-blocking bulk copy or move using chunked direct I/O (with instant O(1) rename
/// fast path for same-volume moves).
pub fn execute_bulk_copy_or_move(
    sources: &[PathBuf],
    dest_dir: &Path,
    is_move: bool,
    cancel: &CancellationToken,
    paused: &Arc<AtomicBool>,
    mut on_progress: impl FnMut(TransferProgress),
) -> Result<CopyMoveOutcome> {
    if !dest_dir.exists() {
        fs::create_dir_all(dest_dir)
            .with_context(|| format!("failed to create destination {}", dest_dir.display()))?;
    }

    let (bytes_total, items_total) = measure_sources(sources);
    let mut bytes_done = 0u64;
    let mut items_done = 0usize;
    let mut ema_speed = 0.0f64;
    let mut buf = vec![0u8; COPY_CHUNK_BYTES];
    let mut outcome = CopyMoveOutcome {
        created_paths: Vec::new(),
        moved_pairs: Vec::new(),
    };

    for src in sources {
        check_pause_or_cancel(cancel, paused)?;
        let Some(name) = src.file_name() else {
            continue;
        };

        let target = if is_move {
            let direct = dest_dir.join(name);
            if direct == *src {
                continue;
            }
            if direct.exists() {
                unique_dest_path(dest_dir, name)
            } else {
                direct
            }
        } else {
            unique_dest_path(dest_dir, name)
        };

        // Fast path: same-volume O(1) rename on move.
        if is_move && fs::rename(src, &target).is_ok() {
            let (sz, cnt) = measure_sources(std::slice::from_ref(&target));
            bytes_done += sz;
            items_done += cnt.max(1);
            outcome.moved_pairs.push((src.clone(), target.clone()));
            on_progress(TransferProgress {
                bytes_done,
                bytes_total,
                items_done,
                items_total,
                speed_bps: ema_speed,
                current_item: name.to_string_lossy().into_owned(),
            });
            continue;
        }

        copy_recursive(
            src,
            &target,
            cancel,
            paused,
            &mut buf,
            &mut bytes_done,
            bytes_total,
            &mut items_done,
            items_total,
            &mut ema_speed,
            &mut on_progress,
        )?;

        if is_move {
            if src.is_dir() {
                fs::remove_dir_all(src)
                    .with_context(|| format!("failed to remove moved dir {}", src.display()))?;
            } else {
                fs::remove_file(src)
                    .with_context(|| format!("failed to remove moved file {}", src.display()))?;
            }
            outcome.moved_pairs.push((src.clone(), target));
        } else {
            outcome.created_paths.push(target);
        }
    }

    Ok(outcome)
}

#[allow(clippy::too_many_arguments)]
fn copy_recursive(
    src: &Path,
    dst: &Path,
    cancel: &CancellationToken,
    paused: &Arc<AtomicBool>,
    buf: &mut [u8],
    bytes_done: &mut u64,
    bytes_total: u64,
    items_done: &mut usize,
    items_total: usize,
    ema_speed: &mut f64,
    on_progress: &mut impl FnMut(TransferProgress),
) -> Result<()> {
    check_pause_or_cancel(cancel, paused)?;
    let meta = fs::symlink_metadata(src)
        .with_context(|| format!("cannot stat {}", src.display()))?;

    let item_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| src.display().to_string());

    if meta.is_dir() {
        fs::create_dir_all(dst)
            .with_context(|| format!("cannot create directory {}", dst.display()))?;
        *items_done += 1;
        on_progress(TransferProgress {
            bytes_done: *bytes_done,
            bytes_total,
            items_done: *items_done,
            items_total,
            speed_bps: *ema_speed,
            current_item: item_name,
        });

        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_dst = dst.join(entry.file_name());
            copy_recursive(
                &entry.path(),
                &child_dst,
                cancel,
                paused,
                buf,
                bytes_done,
                bytes_total,
                items_done,
                items_total,
                ema_speed,
                on_progress,
            )?;
        }
        return Ok(());
    }

    let mut reader =
        File::open(src).with_context(|| format!("failed to open source {}", src.display()))?;
    let mut writer = File::create(dst)
        .with_context(|| format!("failed to create destination {}", dst.display()))?;

    loop {
        check_pause_or_cancel(cancel, paused)?;
        let t0 = Instant::now();
        let n = reader.read(buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        *bytes_done += n as u64;

        let dt = t0.elapsed().as_secs_f64().max(1e-6);
        let inst_speed = (n as f64) / dt;
        *ema_speed = if *ema_speed <= 0.0 {
            inst_speed
        } else {
            0.25 * inst_speed + 0.75 * *ema_speed
        };

        on_progress(TransferProgress {
            bytes_done: *bytes_done,
            bytes_total,
            items_done: *items_done,
            items_total,
            speed_bps: *ema_speed,
            current_item: item_name.clone(),
        });
    }

    writer.flush()?;
    if let Ok(mtime) = meta.modified() {
        let _ = writer.set_modified(mtime);
    }

    *items_done += 1;
    on_progress(TransferProgress {
        bytes_done: *bytes_done,
        bytes_total,
        items_done: *items_done,
        items_total,
        speed_bps: *ema_speed,
        current_item: item_name,
    });

    Ok(())
}

fn check_pause_or_cancel(cancel: &CancellationToken, paused: &AtomicBool) -> Result<()> {
    while paused.load(Ordering::Relaxed) {
        if cancel.is_cancelled() {
            bail!("operation cancelled");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if cancel.is_cancelled() {
        bail!("operation cancelled");
    }
    Ok(())
}
