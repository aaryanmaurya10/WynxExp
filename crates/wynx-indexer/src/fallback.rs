use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use anyhow::Result;
use jwalk::WalkDir;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::RwLock;
use tracing::{info, warn};
use wynx_core::{FileFlags, VolumeId};

use crate::arena::{FxBuildHasher, IndexStore, NodeId};

/// Scans a non-NTFS volume (FAT32, exFAT, network share, or unprivileged fallback)
/// using parallel `jwalk` traversal.
pub fn scan_fallback_volume(
    root: &str,
    volume_id: VolumeId,
    store: &mut IndexStore,
) -> Result<usize> {
    let start = Instant::now();
    let root_node = store.volumes[volume_id as usize].root_node;
    let mut dir_map: HashMap<String, NodeId, FxBuildHasher> = HashMap::default();
    let norm_root = root.trim_end_matches(['\\', '/']).to_string();
    dir_map.insert(norm_root.clone(), root_node);

    let mut synthetic_frn = 1_000_000_u64;
    let mut count = 0usize;

    // `sort(false)` + parallel directory reading maximizes throughput on large trees.
    // Prune massive OS servicing/recycle traps when doing unprivileged drive-root fallback scans.
    let walker = WalkDir::new(root)
        .skip_hidden(false)
        .sort(false)
        .process_read_dir(|_depth, _path, _read_dir_state, children| {
            children.retain(|res| {
                let Ok(child) = res else { return false };
                if child.file_type.is_dir() {
                    let name = child.file_name.to_string_lossy();
                    if name.eq_ignore_ascii_case("WinSxS")
                        || name.eq_ignore_ascii_case("System Volume Information")
                        || name.eq_ignore_ascii_case("$Recycle.Bin")
                        || name.eq_ignore_ascii_case("$WINDOWS.~BT")
                        || name.eq_ignore_ascii_case("SoftwareDistribution")
                    {
                        return false;
                    }
                }
                true
            });
        });

    for entry_res in walker {
        let Ok(entry) = entry_res else {
            continue;
        };
        if entry.depth == 0 {
            continue;
        }

        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let parent_key = path
            .parent()
            .and_then(|p| p.to_str())
            .map(|s| s.trim_end_matches(['\\', '/']))
            .unwrap_or(&norm_root);

        let parent_id = dir_map.get(parent_key).copied().unwrap_or(root_node);
        let is_dir = entry.file_type.is_dir();

        let (size, mtime_ms) = if let Ok(meta) = entry.metadata() {
            let sz = if is_dir { 0 } else { meta.len() };
            let mt = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            (sz, mt)
        } else {
            (0, 0)
        };

        let mut flag_bits = if is_dir { FileFlags::DIRECTORY } else { 0 };
        if name.starts_with('.') {
            flag_bits |= FileFlags::HIDDEN;
        }

        synthetic_frn += 1;
        let node_id = store.alloc_node(
            volume_id,
            synthetic_frn,
            parent_id,
            name,
            FileFlags(flag_bits),
            size,
            mtime_ms,
        );
        count += 1;

        if is_dir {
            if let Some(full_str) = path.to_str() {
                dir_map.insert(full_str.trim_end_matches(['\\', '/']).to_string(), node_id);
            }
        }
    }

    let scan_ms = start.elapsed().as_millis() as u64;
    if let Some(v) = store.volumes.get_mut(volume_id as usize) {
        v.info.scan_ms = scan_ms;
    }

    info!(volume = %root, entries = count, scan_ms, "Fallback directory scan complete");
    Ok(count)
}

/// Real-time watcher for non-NTFS roots powered by Win32 `ReadDirectoryChangesW` via `notify`.
pub struct FallbackWatcherHandle {
    _watcher: RecommendedWatcher,
}

impl FallbackWatcherHandle {
    pub fn spawn(
        root: &str,
        volume_id: VolumeId,
        store: Arc<RwLock<IndexStore>>,
    ) -> Result<Self> {
        let root_path = Path::new(root).to_path_buf();
        let mut synthetic_frn = 10_000_000_u64;

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) => {
                    let mut guard = store.write();
                    let root_node = guard.volumes[volume_id as usize].root_node;
                    for p in event.paths {
                        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                            continue;
                        };
                        let is_dir = p.is_dir();
                        let flags = FileFlags(if is_dir { FileFlags::DIRECTORY } else { 0 });
                        synthetic_frn += 1;
                        let id = guard.alloc_node(
                            volume_id,
                            synthetic_frn,
                            root_node,
                            name,
                            flags,
                            0,
                            0,
                        );
                        guard.trigrams.mark_dirty(id);
                        guard.usn_events_processed += 1;
                    }
                }
                EventKind::Remove(_) => {
                    // Best-effort event telemetry; full path tombstoning will be refined in M2.
                    let mut guard = store.write();
                    guard.usn_events_processed += 1;
                }
                _ => {}
            }
        })?;

        if let Err(err) = watcher.watch(&root_path, RecursiveMode::Recursive) {
            warn!(volume = %root, error = %err, "Failed to start fallback watcher");
        }

        Ok(Self { _watcher: watcher })
    }
}
