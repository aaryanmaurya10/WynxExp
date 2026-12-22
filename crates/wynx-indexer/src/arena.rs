use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::mem::size_of;

use wynx_core::{FileFlags, IndexStats, VolumeId, VolumeInfo, VolumeKind};

/// Normalizes a volume/directory root string (`"e:"` / `"E:\\"` -> `"E:\\"`).
#[must_use]
pub fn normalize_volume_root(root: &str) -> String {
    let trimmed = root.trim().trim_end_matches(['\\', '/']);
    if let Some(rest) = trimmed.strip_prefix("\\\\?\\") {
        return normalize_volume_root(rest);
    }
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        let ch = trimmed.chars().next().unwrap_or('C').to_ascii_uppercase();
        return format!("{ch}:\\");
    }
    trimmed.to_ascii_uppercase()
}

/// Sentinel value indicating no parent or missing node.
pub const NONE_NODE: u32 = u32::MAX;

/// NTFS root directory always resides at MFT record index 5 (lower 48 bits of FRN).
pub const NTFS_ROOT_MFT_INDEX: u64 = 5;
pub const NTFS_FRN_INDEX_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;

/// Fast non-cryptographic hasher for internal FRN and trigram maps.
#[derive(Default)]
pub struct FxHasher {
    hash: u64,
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.hash;
        for &b in bytes {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(K);
        }
        self.hash = h;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        self.hash = (self.hash.rotate_left(5) ^ i).wrapping_mul(K);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(i as u64);
    }
}

pub type FxBuildHasher = BuildHasherDefault<FxHasher>;
pub type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;
pub type NodeId = u32;

/// Interns lowercased file extensions to `u16` IDs (`0` = no extension).
#[derive(Debug, Default)]
pub struct ExtInterner {
    map: FxHashMap<String, u16>,
    names: Vec<String>,
}

impl ExtInterner {
    pub fn new() -> Self {
        let mut interner = Self::default();
        interner.names.push(String::new()); // 0 => ""
        interner
    }

    pub fn intern(&mut self, ext_lower: &str) -> u16 {
        if ext_lower.is_empty() {
            return 0;
        }
        if let Some(&id) = self.map.get(ext_lower) {
            return id;
        }
        if self.names.len() >= (u16::MAX as usize) {
            return u16::MAX;
        }
        let id = self.names.len() as u16;
        let owned = ext_lower.to_string();
        self.names.push(owned.clone());
        self.map.insert(owned, id);
        id
    }

    #[inline]
    pub fn lookup(&self, ext_lower: &str) -> Option<u16> {
        if ext_lower.is_empty() {
            return Some(0);
        }
        self.map.get(ext_lower).copied()
    }

    #[inline]
    pub fn resolve(&self, id: u16) -> &str {
        self.names.get(id as usize).map_or("", String::as_str)
    }

    pub fn memory_bytes(&self) -> usize {
        self.names.capacity() * size_of::<String>()
            + self.names.iter().map(String::capacity).sum::<usize>()
    }
}

/// Computes a 64-bit lowercased character-presence bitmask for fast SIMD-free rejection.
/// If `(entry_mask & query_mask) != query_mask`, the entry cannot contain all characters
/// in the query (for ASCII-folded substring and fuzzy patterns).
#[inline]
#[must_use]
pub fn char_presence_mask(bytes: &[u8]) -> u64 {
    let mut mask = 0u64;
    for &b in bytes {
        let bit = match b.to_ascii_lowercase() {
            b'a'..=b'z' => (b.to_ascii_lowercase() - b'a') as u32,
            b'0'..=b'9' => 26 + (b - b'0') as u32,
            b'.' => 36,
            b'_' => 37,
            b'-' => 38,
            b' ' => 39,
            b'(' => 40,
            b')' => 41,
            b'[' => 42,
            b']' => 43,
            b'{' => 44,
            b'}' => 45,
            b'+' => 46,
            b'@' => 47,
            b'#' => 48,
            b'$' => 49,
            b'%' => 50,
            b'&' => 51,
            b',' => 52,
            b';' => 53,
            b'\'' => 54,
            b'!' => 55,
            b'=' => 56,
            b'~' => 57,
            0x80..=0xFF => 63,
            _ => 62,
        };
        mask |= 1u64 << bit;
    }
    mask
}

/// Extracts the lowercased extension slice from a filename (`"foo.RS"` -> `Some("rs")`).
#[inline]
#[must_use]
pub fn extract_extension(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(&name[dot + 1..])
}

/// Packs 3 lowercased ASCII bytes into a 24-bit trigram key.
#[inline]
#[must_use]
pub fn pack_trigram(a: u8, b: u8, c: u8) -> u32 {
    ((a.to_ascii_lowercase() as u32) << 16)
        | ((b.to_ascii_lowercase() as u32) << 8)
        | (c.to_ascii_lowercase() as u32)
}

/// Inverted trigram postings index for sub-millisecond substring prefiltering.
#[derive(Debug, Default)]
pub struct TrigramIndex {
    postings: FxHashMap<u32, Vec<NodeId>>,
    /// Nodes created or renamed since the last trigram rebuild; scanned alongside postings.
    pub dirty_nodes: Vec<NodeId>,
}

impl TrigramIndex {
    pub fn clear(&mut self) {
        self.postings.clear();
        self.dirty_nodes.clear();
    }

    pub fn mark_dirty(&mut self, id: NodeId) {
        self.dirty_nodes.push(id);
    }

    /// Rebuilds trigram postings from all alive entries in the arena.
    pub fn rebuild(&mut self, store: &IndexStoreSnapshotRef<'_>) {
        self.postings.clear();
        self.dirty_nodes.clear();

        let len = store.alive.len();
        for idx in 0..len {
            if store.alive[idx] == 0 {
                continue;
            }
            let name = store.name_bytes(idx);
            if name.len() < 3 {
                continue;
            }
            // Deduplicate trigrams within a single filename (short names, tiny stack buffer).
            let mut seen = [0u32; 64];
            let mut seen_len = 0usize;
            for win in name.windows(3) {
                let key = pack_trigram(win[0], win[1], win[2]);
                if seen[..seen_len].contains(&key) {
                    continue;
                }
                if seen_len < seen.len() {
                    seen[seen_len] = key;
                    seen_len += 1;
                }
                self.postings.entry(key).or_default().push(idx as NodeId);
            }
        }
    }

    /// Returns candidate `NodeId`s containing all trigrams in `pattern` (plus dirty nodes).
    /// Returns `None` if `pattern.len() < 3` or a trigram exceeds usefulness.
    pub fn query_candidates(&self, pattern: &[u8]) -> Option<Vec<NodeId>> {
        if pattern.len() < 3 || self.postings.is_empty() {
            return None;
        }

        let mut lists: Vec<&[NodeId]> = Vec::with_capacity(pattern.len().saturating_sub(2));
        for win in pattern.windows(3) {
            let key = pack_trigram(win[0], win[1], win[2]);
            let Some(posting) = self.postings.get(&key) else {
                // Trigram doesn't exist in static postings; only dirty nodes could match.
                return Some(self.dirty_nodes.clone());
            };
            lists.push(posting.as_slice());
        }

        if lists.is_empty() {
            return None;
        }

        // Start from the rarest (shortest) posting list and intersect in sorted order.
        lists.sort_unstable_by_key(|l| l.len());
        let mut candidates = lists[0].to_vec();
        for other in &lists[1..] {
            intersect_sorted_in_place(&mut candidates, other);
            if candidates.is_empty() {
                break;
            }
        }

        if !self.dirty_nodes.is_empty() {
            candidates.extend_from_slice(&self.dirty_nodes);
            candidates.sort_unstable();
            candidates.dedup();
        }

        Some(candidates)
    }

    pub fn memory_bytes(&self) -> usize {
        self.postings.capacity() * (size_of::<u32>() + size_of::<Vec<NodeId>>())
            + self
                .postings
                .values()
                .map(|v| v.capacity() * size_of::<NodeId>())
                .sum::<usize>()
            + self.dirty_nodes.capacity() * size_of::<NodeId>()
    }
}

fn intersect_sorted_in_place(a: &mut Vec<NodeId>, b: &[NodeId]) {
    let mut i = 0usize;
    let mut j = 0usize;
    let mut write = 0usize;
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                a[write] = a[i];
                write += 1;
                i += 1;
                j += 1;
            }
        }
    }
    a.truncate(write);
}

/// Lightweight view used to rebuild trigram postings without borrowing conflicts.
pub struct IndexStoreSnapshotRef<'a> {
    pub alive: &'a [u8],
    pub name_arena: &'a [u8],
    pub name_offsets: &'a [u32],
    pub name_lens: &'a [u16],
}

impl<'a> IndexStoreSnapshotRef<'a> {
    #[inline]
    pub fn name_bytes(&self, idx: usize) -> &'a [u8] {
        let start = self.name_offsets[idx] as usize;
        let len = self.name_lens[idx] as usize;
        &self.name_arena[start..start + len]
    }
}

/// Per-volume bookkeeping stored alongside the global SoA entry table.
#[derive(Debug, Clone)]
pub struct VolumeEntry {
    pub info: VolumeInfo,
    pub root_node: NodeId,
}

/// Structure-of-Arrays (SoA) in-memory file index with a contiguous UTF-8 filename arena.
#[derive(Debug)]
pub struct IndexStore {
    pub volumes: Vec<VolumeEntry>,
    pub name_arena: Vec<u8>,
    pub frns: Vec<u64>,
    pub parent_ids: Vec<NodeId>,
    pub volume_ids: Vec<VolumeId>,
    pub name_offsets: Vec<u32>,
    pub name_lens: Vec<u16>,
    pub ext_ids: Vec<u16>,
    pub flags: Vec<FileFlags>,
    pub sizes: Vec<u64>,
    pub mtimes_ms: Vec<i64>,
    pub char_masks: Vec<u64>,
    /// `1` = active, `0` = tombstoned.
    pub alive: Vec<u8>,
    pub free_list: Vec<NodeId>,

    /// Maps `(volume_id, frn_48bit_or_full)` -> `NodeId` for O(1) USN updates & parent joins.
    pub frn_to_node: FxHashMap<(VolumeId, u64), NodeId>,
    pub exts: ExtInterner,
    pub trigrams: TrigramIndex,

    pub initial_scan_ms: u64,
    pub usn_events_processed: u64,
}

impl Default for IndexStore {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexStore {
    pub fn new() -> Self {
        Self::with_arena_capacity(16 * 1024 * 1024)
    }

    pub fn with_arena_capacity(cap: usize) -> Self {
        Self {
            volumes: Vec::new(),
            name_arena: Vec::with_capacity(cap),
            frns: Vec::new(),
            parent_ids: Vec::new(),
            volume_ids: Vec::new(),
            name_offsets: Vec::new(),
            name_lens: Vec::new(),
            ext_ids: Vec::new(),
            flags: Vec::new(),
            sizes: Vec::new(),
            mtimes_ms: Vec::new(),
            char_masks: Vec::new(),
            alive: Vec::new(),
            free_list: Vec::new(),
            frn_to_node: FxHashMap::default(),
            exts: ExtInterner::new(),
            trigrams: TrigramIndex::default(),
            initial_scan_ms: 0,
            usn_events_processed: 0,
        }
    }

    pub fn clear(&mut self) {
        self.volumes.clear();
        self.name_arena.clear();
        self.frns.clear();
        self.parent_ids.clear();
        self.volume_ids.clear();
        self.name_offsets.clear();
        self.name_lens.clear();
        self.ext_ids.clear();
        self.flags.clear();
        self.sizes.clear();
        self.mtimes_ms.clear();
        self.char_masks.clear();
        self.alive.clear();
        self.free_list.clear();
        self.frn_to_node.clear();
        self.exts = ExtInterner::new();
        self.trigrams.clear();
        self.initial_scan_ms = 0;
    }

    /// Registers a volume and allocates its root `NodeId`.
    pub fn register_volume(&mut self, root: String, label: String, kind: VolumeKind) -> VolumeId {
        let vol_id = self.volumes.len() as VolumeId;
        let root_node = self.alloc_node(
            vol_id,
            NTFS_ROOT_MFT_INDEX,
            NONE_NODE,
            "",
            FileFlags(FileFlags::DIRECTORY),
            0,
            0,
        );
        // Volume root itself isn't returned as a normal search hit; mark alive=0 or keep excluded.
        // Keeping alive=0 prevents "" from matching wildcard queries while path walks still traverse it.
        self.alive[root_node as usize] = 0;

        self.volumes.push(VolumeEntry {
            info: VolumeInfo {
                id: vol_id,
                root,
                label,
                kind,
                entry_count: 0,
                usn_active: false,
                last_usn: 0,
                scan_ms: 0,
            },
            root_node,
        });
        vol_id
    }

    /// Inserts or updates a file/directory node, returning its `NodeId`.
    #[allow(clippy::too_many_arguments)]
    pub fn alloc_node(
        &mut self,
        volume_id: VolumeId,
        frn: u64,
        parent_id: NodeId,
        name: &str,
        flags: FileFlags,
        size: u64,
        mtime_ms: i64,
    ) -> NodeId {
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len().min(u16::MAX as usize);
        let name_off = self.name_arena.len() as u32;
        self.name_arena.extend_from_slice(&name_bytes[..name_len]);

        let ext_id = if flags.is_dir() {
            0
        } else if let Some(ext) = extract_extension(name) {
            let mut lower_buf = [0u8; 32];
            if ext.len() <= lower_buf.len() && ext.is_ascii() {
                for (dst, &src) in lower_buf.iter_mut().zip(ext.as_bytes()) {
                    *dst = src.to_ascii_lowercase();
                }
                let lower = std::str::from_utf8(&lower_buf[..ext.len()]).unwrap_or("");
                self.exts.intern(lower)
            } else {
                self.exts.intern(&ext.to_ascii_lowercase())
            }
        } else {
            0
        };

        let mask = char_presence_mask(&name_bytes[..name_len]);

        let node_id = if let Some(reused) = self.free_list.pop() {
            let idx = reused as usize;
            self.frns[idx] = frn;
            self.parent_ids[idx] = parent_id;
            self.volume_ids[idx] = volume_id;
            self.name_offsets[idx] = name_off;
            self.name_lens[idx] = name_len as u16;
            self.ext_ids[idx] = ext_id;
            self.flags[idx] = flags;
            self.sizes[idx] = size;
            self.mtimes_ms[idx] = mtime_ms;
            self.char_masks[idx] = mask;
            self.alive[idx] = 1;
            reused
        } else {
            let id = self.frns.len() as NodeId;
            self.frns.push(frn);
            self.parent_ids.push(parent_id);
            self.volume_ids.push(volume_id);
            self.name_offsets.push(name_off);
            self.name_lens.push(name_len as u16);
            self.ext_ids.push(ext_id);
            self.flags.push(flags);
            self.sizes.push(size);
            self.mtimes_ms.push(mtime_ms);
            self.char_masks.push(mask);
            self.alive.push(1);
            id
        };

        self.frn_to_node.insert((volume_id, frn), node_id);
        // Also index by 48-bit MFT index for NTFS root/parent matching if distinct.
        let mft_idx = frn & NTFS_FRN_INDEX_MASK;
        if mft_idx == NTFS_ROOT_MFT_INDEX {
            self.frn_to_node.insert((volume_id, mft_idx), node_id);
        }

        if let Some(vol) = self.volumes.get_mut(volume_id as usize) {
            if !name.is_empty() {
                vol.info.entry_count += 1;
            }
        }

        node_id
    }

    /// Upserts a node from a live USN event (create, rename-new, or attribute change).
    pub fn upsert_usn_entry(
        &mut self,
        volume_id: VolumeId,
        frn: u64,
        parent_frn: u64,
        name: &str,
        flags: FileFlags,
    ) -> NodeId {
        let parent_id = self
            .resolve_frn(volume_id, parent_frn)
            .unwrap_or_else(|| self.volumes[volume_id as usize].root_node);

        if let Some(existing) = self.resolve_frn(volume_id, frn) {
            let idx = existing as usize;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len().min(u16::MAX as usize);
            let name_off = self.name_arena.len() as u32;
            self.name_arena.extend_from_slice(&name_bytes[..name_len]);

            self.parent_ids[idx] = parent_id;
            self.name_offsets[idx] = name_off;
            self.name_lens[idx] = name_len as u16;
            self.flags[idx] = flags;
            self.char_masks[idx] = char_presence_mask(&name_bytes[..name_len]);
            self.ext_ids[idx] = if flags.is_dir() {
                0
            } else {
                extract_extension(name)
                    .map(|e| self.exts.intern(&e.to_ascii_lowercase()))
                    .unwrap_or(0)
            };
            if self.alive[idx] == 0 {
                self.alive[idx] = 1;
                if let Some(vol) = self.volumes.get_mut(volume_id as usize) {
                    vol.info.entry_count += 1;
                }
            }
            self.trigrams.mark_dirty(existing);
            existing
        } else {
            let id = self.alloc_node(volume_id, frn, parent_id, name, flags, 0, 0);
            self.trigrams.mark_dirty(id);
            id
        }
    }

    /// Marks an entry as deleted via FRN (USN delete / rename-old).
    pub fn remove_by_frn(&mut self, volume_id: VolumeId, frn: u64) -> bool {
        let Some(node_id) = self.frn_to_node.remove(&(volume_id, frn)) else {
            return false;
        };
        let idx = node_id as usize;
        if idx < self.alive.len() && self.alive[idx] == 1 {
            self.alive[idx] = 0;
            self.free_list.push(node_id);
            if let Some(vol) = self.volumes.get_mut(volume_id as usize) {
                vol.info.entry_count = vol.info.entry_count.saturating_sub(1);
            }
            return true;
        }
        false
    }

    /// Tombstones all active entries belonging to a volume root (e.g. USB ejection/re-scan).
    pub fn remove_volume_by_root(&mut self, root: &str) -> bool {
        let norm = normalize_volume_root(root);
        let matching_ids: Vec<VolumeId> = self
            .volumes
            .iter()
            .filter(|v| normalize_volume_root(&v.info.root) == norm)
            .map(|v| v.info.id)
            .collect();
        if matching_ids.is_empty() {
            return false;
        }
        let mut changed = false;
        for (idx, &vid) in self.volume_ids.iter().enumerate() {
            if matching_ids.contains(&vid) && self.alive[idx] == 1 {
                self.alive[idx] = 0;
                self.free_list.push(idx as NodeId);
                let frn = self.frns[idx];
                self.frn_to_node.remove(&(vid, frn));
                changed = true;
            }
        }
        for vid in matching_ids {
            if let Some(v) = self.volumes.get_mut(vid as usize) {
                v.info.entry_count = 0;
                v.info.usn_active = false;
            }
        }
        changed
    }

    /// Merges all volumes and alive nodes from a standalone `staging` store into `self`,
    /// returning the mapped destination `VolumeId`s for each source volume.
    pub fn merge_from(&mut self, staging: IndexStore) -> Vec<VolumeId> {
        let mut vol_remap = Vec::with_capacity(staging.volumes.len());
        let mut dst_roots = Vec::with_capacity(staging.volumes.len());
        for v in &staging.volumes {
            let dst_vid = self.register_volume(
                v.info.root.clone(),
                v.info.label.clone(),
                v.info.kind,
            );
            let dst_root = self.volumes[dst_vid as usize].root_node;
            self.volumes[dst_vid as usize].info.scan_ms = v.info.scan_ms;
            self.volumes[dst_vid as usize].info.usn_active = v.info.usn_active;
            self.volumes[dst_vid as usize].info.last_usn = v.info.last_usn;
            vol_remap.push(dst_vid);
            dst_roots.push(dst_root);
        }

        let mut node_remap = vec![NONE_NODE; staging.alive.len()];
        for (svid, v) in staging.volumes.iter().enumerate() {
            if let Some(slot) = node_remap.get_mut(v.root_node as usize) {
                *slot = dst_roots[svid];
            }
        }

        for old_id in 0..staging.alive.len() {
            if staging.alive[old_id] == 0 {
                continue;
            }
            let src_vid = staging.volume_ids[old_id] as usize;
            let Some(&dst_vid) = vol_remap.get(src_vid) else {
                continue;
            };
            let name = staging.name_str(old_id as NodeId);
            let new_id = self.alloc_node(
                dst_vid,
                staging.frns[old_id],
                NONE_NODE,
                name,
                staging.flags[old_id],
                staging.sizes[old_id],
                staging.mtimes_ms[old_id],
            );
            node_remap[old_id] = new_id;
        }

        for old_id in 0..staging.alive.len() {
            if staging.alive[old_id] == 0 {
                continue;
            }
            let new_id = node_remap[old_id];
            if new_id == NONE_NODE {
                continue;
            }
            let old_parent = staging.parent_ids[old_id];
            let new_parent = if old_parent == NONE_NODE {
                NONE_NODE
            } else {
                node_remap
                    .get(old_parent as usize)
                    .copied()
                    .unwrap_or(NONE_NODE)
            };
            self.parent_ids[new_id as usize] = new_parent;
        }

        vol_remap
    }

    #[inline]
    pub fn resolve_frn(&self, volume_id: VolumeId, frn: u64) -> Option<NodeId> {
        self.frn_to_node.get(&(volume_id, frn)).copied().or_else(|| {
            let mft_idx = frn & NTFS_FRN_INDEX_MASK;
            if mft_idx == NTFS_ROOT_MFT_INDEX {
                self.frn_to_node.get(&(volume_id, mft_idx)).copied()
            } else {
                None
            }
        })
    }

    /// Rebuilds the trigram inverted index across all active entries.
    pub fn rebuild_trigrams(&mut self) {
        let snap = IndexStoreSnapshotRef {
            alive: &self.alive,
            name_arena: &self.name_arena,
            name_offsets: &self.name_offsets,
            name_lens: &self.name_lens,
        };
        self.trigrams.rebuild(&snap);
    }

    #[inline]
    pub fn name_str(&self, node_id: NodeId) -> &str {
        let idx = node_id as usize;
        let start = self.name_offsets[idx] as usize;
        let len = self.name_lens[idx] as usize;
        std::str::from_utf8(&self.name_arena[start..start + len]).unwrap_or("")
    }

    /// Reconstructs the full Windows path (`C:\Dir\Sub\file.ext`) and returns `(full_path, name_start)`.
    pub fn materialize_path(&self, node_id: NodeId) -> (String, u32) {
        let mut chain: [NodeId; 128] = [NONE_NODE; 128];
        let mut depth = 0usize;
        let mut cur = node_id;

        while cur != NONE_NODE && depth < chain.len() {
            let idx = cur as usize;
            if idx >= self.parent_ids.len() {
                break;
            }
            let name_len = self.name_lens[idx];
            if name_len > 0 {
                chain[depth] = cur;
                depth += 1;
            }
            cur = self.parent_ids[idx];
        }

        let vol_id = self.volume_ids[node_id as usize] as usize;
        let root = self
            .volumes
            .get(vol_id)
            .map_or("", |v| v.info.root.as_str());

        let total_name_bytes: usize = chain[..depth]
            .iter()
            .map(|&n| self.name_lens[n as usize] as usize)
            .sum();

        let mut out = String::with_capacity(root.len() + total_name_bytes + depth);
        out.push_str(root);
        if !out.ends_with('\\') && !out.is_empty() && depth > 0 {
            out.push('\\');
        }

        let mut name_start = out.len() as u32;
        for i in (0..depth).rev() {
            let n = chain[i];
            if i == 0 {
                name_start = out.len() as u32;
            }
            out.push_str(self.name_str(n));
            if i > 0 {
                out.push('\\');
            }
        }

        (out, name_start)
    }

    pub fn stats(&self) -> IndexStats {
        let mut total_entries = 0usize;
        let mut total_directories = 0usize;
        let mut total_files = 0usize;

        for (idx, &is_alive) in self.alive.iter().enumerate() {
            if is_alive == 0 {
                continue;
            }
            total_entries += 1;
            if self.flags[idx].is_dir() {
                total_directories += 1;
            } else {
                total_files += 1;
            }
        }

        let per_node_bytes = size_of::<u64>() // frns
            + size_of::<NodeId>() // parent_ids
            + size_of::<VolumeId>() // volume_ids
            + size_of::<u32>() // name_offsets
            + size_of::<u16>() // name_lens
            + size_of::<u16>() // ext_ids
            + size_of::<FileFlags>() // flags
            + size_of::<u64>() // sizes
            + size_of::<i64>() // mtimes_ms
            + size_of::<u64>() // char_masks
            + size_of::<u8>(); // alive

        let estimated_memory_bytes = self.name_arena.capacity()
            + self.frns.capacity() * per_node_bytes
            + self.frn_to_node.capacity() * (size_of::<(VolumeId, u64)>() + size_of::<NodeId>())
            + self.exts.memory_bytes()
            + self.trigrams.memory_bytes();

        IndexStats {
            total_entries,
            total_directories,
            total_files,
            name_arena_bytes: self.name_arena.len(),
            estimated_memory_bytes,
            initial_scan_ms: self.initial_scan_ms,
            usn_events_processed: self.usn_events_processed,
            volumes: self.volumes.iter().map(|v| v.info.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_removes_volume_without_affecting_others() {
        assert_eq!(normalize_volume_root("e:"), "E:\\");
        assert_eq!(normalize_volume_root("E:\\"), "E:\\");
        assert_eq!(normalize_volume_root("\\\\?\\d:\\"), "D:\\");

        let mut store = IndexStore::new();
        let c_id = store.register_volume("C:\\".into(), "Windows".into(), VolumeKind::Ntfs);
        let c_root = store.volumes[c_id as usize].root_node;
        store.alloc_node(c_id, 100, c_root, "keep.txt", FileFlags(0), 10, 1);

        let e_id = store.register_volume("E:\\".into(), "USB".into(), VolumeKind::Other);
        let e_root = store.volumes[e_id as usize].root_node;
        store.alloc_node(e_id, 200, e_root, "usb_file.pdf", FileFlags(0), 20, 2);

        assert_eq!(store.stats().total_entries, 2);
        assert!(store.remove_volume_by_root("e:"));
        assert_eq!(store.stats().total_entries, 1);
        assert_eq!(store.volumes[c_id as usize].info.entry_count, 1);
        assert_eq!(store.volumes[e_id as usize].info.entry_count, 0);
    }
}
