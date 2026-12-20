use serde::{Deserialize, Serialize};

/// Compact identifier for an indexed volume inside the arena.
pub type VolumeId = u16;

/// Filesystem driver kind detected for a volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VolumeKind {
    Ntfs,
    Fat32,
    ExFat,
    ReFs,
    Network,
    Other,
}

impl VolumeKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ntfs => "NTFS",
            Self::Fat32 => "FAT32",
            Self::ExFat => "exFAT",
            Self::ReFs => "ReFS",
            Self::Network => "Network",
            Self::Other => "Other",
        }
    }
}

/// Metadata describing an indexed volume or mount root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub id: VolumeId,
    /// Root mount path, e.g. `C:\` or `\\server\share\`.
    pub root: String,
    pub label: String,
    pub kind: VolumeKind,
    /// Total active entries indexed on this volume.
    pub entry_count: usize,
    /// Whether real-time USN monitoring is active for this volume.
    pub usn_active: bool,
    /// Last USN cursor seen on this volume (NTFS only).
    pub last_usn: i64,
    /// Initial scan duration in milliseconds.
    pub scan_ms: u64,
}

/// Compact bitflags mirroring key Win32 `FILE_ATTRIBUTE_*` bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileFlags(pub u8);

impl FileFlags {
    pub const DIRECTORY: u8 = 1 << 0;
    pub const HIDDEN: u8 = 1 << 1;
    pub const SYSTEM: u8 = 1 << 2;
    pub const READONLY: u8 = 1 << 3;
    pub const REPARSE_POINT: u8 = 1 << 4;

    #[must_use]
    pub const fn from_win32_attrs(attrs: u32) -> Self {
        const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

        let mut bits = 0u8;
        if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
            bits |= Self::DIRECTORY;
        }
        if attrs & FILE_ATTRIBUTE_HIDDEN != 0 {
            bits |= Self::HIDDEN;
        }
        if attrs & FILE_ATTRIBUTE_SYSTEM != 0 {
            bits |= Self::SYSTEM;
        }
        if attrs & FILE_ATTRIBUTE_READONLY != 0 {
            bits |= Self::READONLY;
        }
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            bits |= Self::REPARSE_POINT;
        }
        Self(bits)
    }

    #[inline]
    #[must_use]
    pub const fn is_dir(self) -> bool {
        self.0 & Self::DIRECTORY != 0
    }

    #[inline]
    #[must_use]
    pub const fn is_hidden(self) -> bool {
        self.0 & Self::HIDDEN != 0
    }

    #[inline]
    #[must_use]
    pub const fn is_system(self) -> bool {
        self.0 & Self::SYSTEM != 0
    }

    #[inline]
    #[must_use]
    pub const fn is_readonly(self) -> bool {
        self.0 & Self::READONLY != 0
    }

    #[inline]
    #[must_use]
    pub const fn is_reparse_point(self) -> bool {
        self.0 & Self::REPARSE_POINT != 0
    }
}

/// Materialized search result returned to the CLI or UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMatch {
    pub volume_id: VolumeId,
    pub full_path: String,
    /// Byte index in `full_path` where the file name begins.
    pub name_start: u32,
    pub flags: FileFlags,
    /// File size in bytes (`0` for directories or if deferred).
    pub size: u64,
    /// Last write timestamp in milliseconds since Unix epoch (`0` if unavailable).
    pub modified_unix_ms: i64,
    /// Relevance score computed by the matcher (higher is better).
    pub score: u32,
}

impl FileMatch {
    #[must_use]
    pub fn name(&self) -> &str {
        self.full_path
            .get(self.name_start as usize..)
            .unwrap_or(&self.full_path)
    }
}

/// Global telemetry snapshot for the in-memory index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStats {
    pub total_entries: usize,
    pub total_directories: usize,
    pub total_files: usize,
    pub name_arena_bytes: usize,
    pub estimated_memory_bytes: usize,
    pub initial_scan_ms: u64,
    pub usn_events_processed: u64,
    pub volumes: Vec<VolumeInfo>,
}
