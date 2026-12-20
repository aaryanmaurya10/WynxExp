//! Async CRUD engine, Win32 Shell COM integration, and lazy thumbnail cache.

pub mod archive;
pub mod direct_io;
pub mod listing;
pub mod queue;
pub mod sta_com;
pub mod types;
pub mod undo;

pub use archive::{ArchiveFormat, archive_stem, default_archive_name, is_archive_path};
pub use listing::{list_directory_fast, restore_recycled_item, sort_entries};
pub use queue::FsEngine;
pub use sta_com::{
    ShellComWorker, ThumbnailBitmap, ThumbnailService, decode_image_rgba,
    pick_background_image_dialog, pick_folder_dialog,
};
pub use types::{DirEntryItem, ListSort, OpId, OpKind, OpSnapshot, OpState};
pub use undo::{UndoAction, UndoStack};
