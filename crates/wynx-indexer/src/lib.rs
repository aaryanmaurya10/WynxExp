//! High-speed NTFS MFT + USN Change Journal indexer and parallel search engine.

pub mod arena;
pub mod fallback;
pub mod ntfs;
pub mod search;

use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use parking_lot::RwLock;
use tracing::{info, warn};
use wynx_core::{IndexStats, SearchQuery, VolumeKind};

use crate::arena::{IndexStore, normalize_volume_root};
use crate::fallback::{FallbackWatcherHandle, scan_fallback_volume};
use crate::ntfs::{
    DetectedVolume, NtfsScanError, NtfsScanMeta, UsnWatcherHandle, discover_volumes,
    scan_ntfs_volume,
};
use crate::search::{SearchOutcome, execute_search};

/// Options controlling how [`IndexerEngine`] scans volumes.
#[derive(Debug, Clone)]
pub struct IndexerConfig {
    /// Optional single drive letter filter (e.g. `Some('C')`).
    pub drive_filter: Option<char>,
    /// If true, falls back to `jwalk` when raw NTFS volume access returns `ACCESS_DENIED`.
    pub fallback_on_access_denied: bool,
    /// Whether to spawn real-time USN / directory watchers after initial scan.
    pub watch_changes: bool,
}

impl Default for IndexerConfig {
    fn default() -> Self {
        Self {
            drive_filter: None,
            fallback_on_access_denied: true,
            watch_changes: true,
        }
    }
}

/// Thread-safe orchestrator holding the in-memory index and active change watchers.
pub struct IndexerEngine {
    store: Arc<RwLock<IndexStore>>,
    usn_watchers: RwLock<Vec<(String, UsnWatcherHandle)>>,
    fallback_watchers: RwLock<Vec<(String, FallbackWatcherHandle)>>,
}

impl Default for IndexerEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexerEngine {
    #[must_use]
    pub fn new() -> Self {
        Self {
            store: Arc::new(RwLock::new(IndexStore::new())),
            usn_watchers: RwLock::new(Vec::new()),
            fallback_watchers: RwLock::new(Vec::new()),
        }
    }

    fn scan_single_volume(
        vol: &DetectedVolume,
        fallback_on_access_denied: bool,
        store: &mut IndexStore,
        ntfs_metas: &mut Vec<(String, NtfsScanMeta)>,
        fallback_roots: &mut Vec<(String, wynx_core::VolumeId)>,
    ) {
        let vol_id = store.register_volume(vol.root.clone(), vol.label.clone(), vol.kind);
        let norm = normalize_volume_root(&vol.root);
        if vol.kind == VolumeKind::Ntfs && !vol.device_path.is_empty() {
            match scan_ntfs_volume(vol, vol_id, store) {
                Ok(meta) => {
                    if meta.journal_id != 0 {
                        ntfs_metas.push((norm, meta));
                    }
                }
                Err(NtfsScanError::AccessDenied(dev)) => {
                    if fallback_on_access_denied {
                        warn!(
                            device = %dev,
                            "Raw NTFS access denied (run elevated or via wynx-service); falling back to jwalk"
                        );
                        let _ = scan_fallback_volume(&vol.root, vol_id, store);
                        fallback_roots.push((vol.root.clone(), vol_id));
                    } else {
                        warn!(device = %dev, "Raw NTFS access denied; skipping volume");
                    }
                }
                Err(err) => {
                    warn!(volume = %vol.root, error = %err, "NTFS scan failed");
                }
            }
        } else {
            let _ = scan_fallback_volume(&vol.root, vol_id, store);
            fallback_roots.push((vol.root.clone(), vol_id));
        }
    }

    fn spawn_watchers_for(
        &self,
        ntfs_metas: Vec<(String, NtfsScanMeta)>,
        fallback_roots: Vec<(String, wynx_core::VolumeId)>,
    ) {
        if !ntfs_metas.is_empty() {
            let mut usn_guard = self.usn_watchers.write();
            for (norm, meta) in ntfs_metas {
                match UsnWatcherHandle::spawn(meta, Arc::clone(&self.store)) {
                    Ok(handle) => usn_guard.push((norm, handle)),
                    Err(err) => warn!(error = %err, "Could not start USN watcher"),
                }
            }
        }

        if !fallback_roots.is_empty() {
            let mut fb_guard = self.fallback_watchers.write();
            for (root, vol_id) in fallback_roots {
                let norm = normalize_volume_root(&root);
                match FallbackWatcherHandle::spawn(&root, vol_id, Arc::clone(&self.store)) {
                    Ok(handle) => fb_guard.push((norm, handle)),
                    Err(err) => warn!(root = %root, error = %err, "Could not start fallback watcher"),
                }
            }
        }
    }

    /// Scans all mounted volumes (or the filtered drive) and starts real-time watchers.
    pub fn index_system(&self, cfg: &IndexerConfig) -> Result<IndexStats> {
        self.stop_watchers();
        let total_start = Instant::now();

        let detected = discover_volumes()?;
        let filtered: Vec<DetectedVolume> = detected
            .into_iter()
            .filter(|v| match cfg.drive_filter {
                Some(d) => v
                    .root
                    .chars()
                    .next()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&d)),
                None => true,
            })
            .collect();

        let mut ntfs_metas = Vec::new();
        let mut fallback_roots = Vec::new();

        {
            let mut store = self.store.write();
            store.clear();

            for vol in &filtered {
                Self::scan_single_volume(
                    vol,
                    cfg.fallback_on_access_denied,
                    &mut store,
                    &mut ntfs_metas,
                    &mut fallback_roots,
                );
            }

            store.rebuild_trigrams();
            store.initial_scan_ms = total_start.elapsed().as_millis() as u64;
        }

        if cfg.watch_changes {
            self.spawn_watchers_for(ntfs_metas, fallback_roots);
        }

        let stats = self.stats();
        info!(
            entries = stats.total_entries,
            scan_ms = stats.initial_scan_ms,
            mem_mb = stats.estimated_memory_bytes / (1024 * 1024),
            "System indexing finished"
        );
        Ok(stats)
    }

    /// Incrementally scans a newly connected volume (e.g. USB flash drive) without clearing
    /// already-indexed volumes, and optionally attaches a live watcher.
    pub fn index_volume_incremental(&self, root: &str, watch: bool) -> Result<IndexStats> {
        let norm = normalize_volume_root(root);
        self.stop_watchers_for_root(&norm);

        let detected = discover_volumes().unwrap_or_default();
        let matched = detected
            .into_iter()
            .find(|v| normalize_volume_root(&v.root) == norm);

        // Build the scanned volume in an isolated staging store so active searches (`store.read()`)
        // never block waiting for filesystem/MFT enumeration.
        let mut staging = IndexStore::with_arena_capacity(256 * 1024);
        let mut ntfs_metas = Vec::new();
        let mut fallback_roots = Vec::new();

        if let Some(vol) = matched {
            Self::scan_single_volume(
                &vol,
                true,
                &mut staging,
                &mut ntfs_metas,
                &mut fallback_roots,
            );
        } else {
            let vol_id =
                staging.register_volume(norm.clone(), "External".into(), VolumeKind::Other);
            let _ = scan_fallback_volume(root, vol_id, &mut staging);
            fallback_roots.push((root.to_string(), vol_id));
        }

        {
            let mut store = self.store.write();
            store.remove_volume_by_root(&norm);
            let vol_remap = store.merge_from(staging);
            for (_, meta) in &mut ntfs_metas {
                if let Some(&mapped) = vol_remap.get(meta.volume_id as usize) {
                    meta.volume_id = mapped;
                }
            }
            for (_, vid) in &mut fallback_roots {
                if let Some(&mapped) = vol_remap.get(*vid as usize) {
                    *vid = mapped;
                }
            }
            store.rebuild_trigrams();
        }

        if watch {
            self.spawn_watchers_for(ntfs_metas, fallback_roots);
        }

        let stats = self.stats();
        info!(volume = %norm, total_entries = stats.total_entries, "Incremental volume indexed");
        Ok(stats)
    }

    /// Stops watchers and removes all indexed entries for an ejected/disconnected volume.
    pub fn remove_volume(&self, root: &str) -> bool {
        let norm = normalize_volume_root(root);
        self.stop_watchers_for_root(&norm);
        let mut store = self.store.write();
        if store.remove_volume_by_root(&norm) {
            store.rebuild_trigrams();
            info!(volume = %norm, "Removed disconnected volume from search index");
            true
        } else {
            false
        }
    }

    /// Indexes an arbitrary directory path via `jwalk` (useful for unprivileged or targeted tests).
    pub fn index_directory(&self, root: &str, watch: bool) -> Result<IndexStats> {
        self.stop_watchers();
        let total_start = Instant::now();

        let vol_id = {
            let mut store = self.store.write();
            store.clear();
            let vol_id = store.register_volume(root.to_string(), "Custom".into(), VolumeKind::Other);
            scan_fallback_volume(root, vol_id, &mut store)?;
            store.rebuild_trigrams();
            store.initial_scan_ms = total_start.elapsed().as_millis() as u64;
            vol_id
        };

        if watch {
            let norm = normalize_volume_root(root);
            if let Ok(handle) =
                FallbackWatcherHandle::spawn(root, vol_id, Arc::clone(&self.store))
            {
                self.fallback_watchers.write().push((norm, handle));
            }
        }

        Ok(self.stats())
    }

    pub fn search(&self, query: &SearchQuery) -> SearchOutcome {
        let store = self.store.read();
        execute_search(&store, query)
    }

    pub fn stats(&self) -> IndexStats {
        self.store.read().stats()
    }

    pub fn stop_watchers_for_root(&self, norm_root: &str) {
        let mut usn = self.usn_watchers.write();
        let mut idx = 0;
        while idx < usn.len() {
            if usn[idx].0 == norm_root {
                let (_, handle) = usn.swap_remove(idx);
                handle.stop();
            } else {
                idx += 1;
            }
        }
        self.fallback_watchers
            .write()
            .retain(|(r, _)| r != norm_root);
    }

    pub fn stop_watchers(&self) {
        let usn = std::mem::take(&mut *self.usn_watchers.write());
        for (_, w) in usn {
            w.stop();
        }
        self.fallback_watchers.write().clear();
    }
}
