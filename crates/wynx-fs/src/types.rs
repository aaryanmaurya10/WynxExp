use std::path::PathBuf;

use wynx_core::FileFlags;

/// Unique identifier for an asynchronous file operation.
pub type OpId = u64;

/// A single entry displayed in the virtualized explorer list or grid.
#[derive(Debug, Clone)]
pub struct DirEntryItem {
    pub name: String,
    pub full_path: PathBuf,
    pub ext: String,
    pub flags: FileFlags,
    pub size: u64,
    pub modified_unix_ms: i64,
}

/// Column used for sorting directory listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListSort {
    #[default]
    NameAsc,
    NameDesc,
    SizeDesc,
    ModifiedDesc,
    TypeAsc,
}

/// Kind of filesystem mutation tracked in the operation queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpKind {
    Copy {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        use_shell_ui: bool,
    },
    Move {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        use_shell_ui: bool,
    },
    Rename {
        path: PathBuf,
        new_name: String,
    },
    Trash {
        paths: Vec<PathBuf>,
    },
    DeletePermanent {
        paths: Vec<PathBuf>,
    },
    CreateDir {
        path: PathBuf,
    },
    CreateFile {
        path: PathBuf,
    },
    Compress {
        sources: Vec<PathBuf>,
        dest_archive: PathBuf,
    },
    Expand {
        archive: PathBuf,
        dest_dir: PathBuf,
        into_subfolder: bool,
    },
}

impl OpKind {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Copy { sources, .. } => format!("Copy {} item(s)", sources.len()),
            Self::Move { sources, .. } => format!("Move {} item(s)", sources.len()),
            Self::Rename { new_name, .. } => format!("Rename to {new_name}"),
            Self::Trash { paths } => format!("Recycle {} item(s)", paths.len()),
            Self::DeletePermanent { paths } => format!("Delete {} item(s)", paths.len()),
            Self::CreateDir { path } => format!(
                "New folder {}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("")
            ),
            Self::CreateFile { path } => format!(
                "New file {}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("")
            ),
            Self::Compress { dest_archive, .. } => format!(
                "Compress {}",
                dest_archive
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archive")
            ),
            Self::Expand { archive, .. } => format!(
                "Expand {}",
                archive
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archive")
            ),
        }
    }
}

/// Lifecycle state of a queued or active file operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpState {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed(String),
}

impl OpState {
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed(_))
    }
}

/// Live telemetry snapshot for a single operation in the queue.
#[derive(Debug, Clone)]
pub struct OpSnapshot {
    pub id: OpId,
    pub label: String,
    pub state: OpState,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub items_done: usize,
    pub items_total: usize,
    /// Smoothed transfer rate in bytes/sec.
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
    pub current_item: String,
}

impl OpSnapshot {
    #[must_use]
    pub fn progress_fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        } else if self.items_total > 0 {
            (self.items_done as f64 / self.items_total as f64).clamp(0.0, 1.0) as f32
        } else if matches!(self.state, OpState::Completed) {
            1.0
        } else {
            0.0
        }
    }
}
