//! Shared domain types, appearance config, search query parsing, and Named Pipe IPC framing for WynxExp.

pub mod config;
pub mod ipc;
pub mod palette_extract;
pub mod query;
pub mod types;

pub use config::{
    AppConfig, AppearanceConfig, BackdropMode, BackgroundStyle, BorderGlowStyle,
    ColorPalettePreset, HOME_SENTINEL, HomeConfig, OPTIONS_SENTINEL, RECYCLE_BIN_SENTINEL,
    RecentFileEntry, ThemeMode, ViewMode, is_home_path, is_options_path, is_recycle_bin_path,
};
pub use ipc::{IpcRequest, IpcResponse, PIPE_NAME, read_frame, write_frame};
pub use palette_extract::{ExtractedWallpaperPalette, extract_best_accents_from_rgba};
pub use query::{EntryTypeFilter, SearchMode, SearchQuery, SortOrder};
pub use types::{FileFlags, FileMatch, IndexStats, VolumeId, VolumeInfo, VolumeKind};

/// Canonical author and provenance constants compiled into all WynxExp binaries.
pub const WYNXEXP_AUTHOR: &str = "Aaryan Maurya";
pub const WYNXEXP_GITHUB_USER: &str = "aaryanmaurya10";
pub const WYNXEXP_REPOSITORY: &str = "https://github.com/aaryanmaurya10/WynxExp";
pub const WYNXEXP_PROVENANCE: &str =
    "WynxExp — Original work by Aaryan Maurya (@aaryanmaurya10) · https://github.com/aaryanmaurya10/WynxExp";

#[cfg(test)]
mod provenance_tests {
    use super::*;

    #[test]
    fn provenance_constants_identify_author_and_repo() {
        assert_eq!(WYNXEXP_AUTHOR, "Aaryan Maurya");
        assert_eq!(WYNXEXP_GITHUB_USER, "aaryanmaurya10");
        assert!(WYNXEXP_REPOSITORY.contains("aaryanmaurya10/WynxExp"));
        assert!(WYNXEXP_PROVENANCE.contains(WYNXEXP_AUTHOR));
    }
}
