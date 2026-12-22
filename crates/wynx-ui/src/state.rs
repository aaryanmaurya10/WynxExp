use std::collections::HashSet;
use std::path::PathBuf;

use wynx_core::{
    AppConfig, BackdropMode, BackgroundStyle, BorderGlowStyle, ColorPalettePreset, FileFlags,
    FileMatch, ThemeMode, ViewMode,
};
use wynx_fs::{ArchiveFormat, DirEntryItem, ListSort};

/// Unified display item shown in the virtualized explorer list (directory listing or global search hit).
#[derive(Debug, Clone)]
pub struct ExplorerRow {
    pub name: String,
    pub full_path: PathBuf,
    pub flags: FileFlags,
    pub size: u64,
    pub modified_unix_ms: i64,
    pub ext: String,
}

impl From<DirEntryItem> for ExplorerRow {
    fn from(d: DirEntryItem) -> Self {
        Self {
            name: d.name,
            full_path: d.full_path,
            flags: d.flags,
            size: d.size,
            modified_unix_ms: d.modified_unix_ms,
            ext: d.ext,
        }
    }
}

impl From<FileMatch> for ExplorerRow {
    fn from(m: FileMatch) -> Self {
        let name = m.name().to_string();
        let path = PathBuf::from(&m.full_path);
        let ext = if m.flags.is_dir() {
            String::new()
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        Self {
            name,
            full_path: path,
            flags: m.flags,
            size: m.size,
            modified_unix_ms: m.modified_unix_ms,
            ext,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ViewLayoutMetrics {
    pub cols: usize,
    pub cell_w: f32,
    pub cell_h: f32,
    pub icon_sz: f32,
    pub gap_x: f32,
    pub gap_y: f32,
    pub start_x: f32,
    pub show_column_header: bool,
}

#[derive(Debug, Clone)]
pub struct SidebarLocation {
    pub label: String,
    pub path: PathBuf,
    pub is_drive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    BlurRadius,
    Opacity,
    Refraction,
    Specular,
    ChromaticAberration,
    Contrast,
    AccentIntensity,
    BorderGlowIntensity,
    BgImageDim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionsTab {
    #[default]
    Appearance,
    BordersAndGlass,
    Background,
    Features,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingAction {
    SetOptionsTab(OptionsTab),
    SetTheme(ThemeMode),
    SetPalette(ColorPalettePreset),
    SetBackdrop(BackdropMode),
    SetBackgroundStyle(BackgroundStyle),
    BrowseBackgroundImage,
    ClearBackgroundImage,
    ToggleAutoAccentFromBg,
    MatchAccentFromBackground,
    ToggleInteractiveBackground,
    SetAccent([f32; 3]),
    SetSecondaryAccent([f32; 3]),
    SetTint([f32; 3]),
    ToggleWaveAccentGlow,
    ToggleAccentChromeBorders,
    ToggleGlowingBorders,
    SetBorderGlowStyle(BorderGlowStyle),
    ToggleReducedTransparency,
    ToggleReducedMotion,
    ToggleAutoGpuFallback,
    ToggleShowHidden,
    ToggleShowExtensions,
    ToggleUseRecycleBin,
    ToggleConfirmPermanentDelete,
    ToggleShowDockLabels,
    CycleRowDensity,
    SetViewMode(ViewMode),
    AdjustIconSize(f32),
    ResetDefaults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewFilter {
    #[default]
    All,
    DirsOnly,
    FilesOnly,
}

impl ViewFilter {
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::DirsOnly,
            Self::DirsOnly => Self::FilesOnly,
            Self::FilesOnly => Self::All,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Filter",
            Self::DirsOnly => "Dirs",
            Self::FilesOnly => "Files",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuAction {
    Open,
    OpenWith,
    OpenInNewTab,
    Copy,
    Cut,
    Paste,
    Rename,
    CopyPath,
    Share,
    Trash,
    DeletePermanent,
    Properties,
    NewFolder,
    NewFile,
    Refresh,
    ToggleShowHidden,
    OpenSettings,
    TogglePin,
    TogglePinCurrentDir,
    OpenContainingFolder,
    RemoveRecent,
    RestoreFromTrash,
    SetAsBackground,
    CompressPrompt,
    ExpandHere,
    ExpandSubfolder,
    ExpandPickDest,
}

#[derive(Debug, Clone)]
pub struct CompressModalState {
    pub sources: Vec<PathBuf>,
    pub name: String,
    pub format: ArchiveFormat,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub target_row: Option<usize>,
    pub target_path: Option<PathBuf>,
    pub from_recent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizePanel {
    Sidebar,
    Inspector,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HitAction {
    NavBack,
    NavForward,
    NavUp,
    RefreshDir,
    NavigatePath(PathBuf),
    OpenPath(PathBuf),
    OpenRecentFile(PathBuf),
    UnpinPath(PathBuf),
    SwitchTab(usize),
    CloseTab(usize),
    NewTab,
    ClearRecentFiles,
    FocusPathEdit,
    FocusSearch,
    CloseFinder,
    InsertSearchPrefix(String),
    ClearSearch,
    NewFolder,
    CycleFilter,
    Undo,
    Redo,
    CycleSort,
    ToggleViewMenu,
    ToggleInspector,
    ToggleSettings,
    TogglePalette,
    ConfirmDeletePermanent,
    CancelDeleteConfirm,
    SetCompressFormat(ArchiveFormat),
    ConfirmCompress,
    CancelCompress,
    SortBy(ListSort),
    SidebarItem(usize),
    FileRow(usize),
    CancelOp(u64),
    TogglePauseOp(u64),
    Setting(SettingAction),
    SliderStart(SliderKind),
    StartResize(ResizePanel),
    ContextAction(ContextMenuAction),
    WinMinimize,
    WinMaximize,
    WinClose,
    Noop,
}

#[derive(Debug, Clone)]
pub struct HitBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: HitAction,
}

impl HitBox {
    #[must_use]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone)]
pub struct SliderTrack {
    pub kind: SliderKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub min: f32,
    pub max: f32,
}

impl SliderTrack {
    #[must_use]
    pub fn value_at_x(&self, px: f32) -> f32 {
        let t = ((px - self.x) / self.w.max(1.0)).clamp(0.0, 1.0);
        self.min + t * (self.max - self.min)
    }
}

/// Destination semantics for an active drag-and-drop operation.
#[derive(Debug, Clone, PartialEq)]
pub enum DropAction {
    /// Move or copy dragged items into a directory on disk.
    IntoDir(PathBuf),
    /// Move dragged items to the Windows Recycle Bin.
    IntoTrash,
    /// Pin dragged folder(s) or file(s) into Quick Access.
    PinToQuickAccess,
    /// Drop dragged items into another open browser tab's directory.
    IntoTab(usize),
}

#[derive(Debug, Clone)]
pub struct DropTargetHitBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
    pub action: DropAction,
}

impl DropTargetHitBox {
    #[must_use]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Active in-app or OS-external drag payload.
#[derive(Debug, Clone)]
pub struct DragState {
    pub sources: Vec<PathBuf>,
    pub is_external: bool,
    pub label: String,
}

/// Transient tab shrinking away smoothly after closing.
#[derive(Debug, Clone)]
pub struct ClosingTab {
    pub index: usize,
    pub title: String,
    pub is_home: bool,
    pub is_trash: bool,
    pub is_search: bool,
    pub anim: f32,
}

/// Per-tab navigation and view state allowing simultaneous open directories.
#[derive(Debug, Clone)]
pub struct ExplorerTab {
    pub id: u64,
    pub open_anim: f32,
    pub current_dir: PathBuf,
    pub history: Vec<PathBuf>,
    pub history_idx: usize,
    pub entries: Vec<ExplorerRow>,
    pub selected: HashSet<usize>,
    pub focused_idx: Option<usize>,
    pub selection_anchor: Option<usize>,
    pub scroll_y: f32,
    pub target_scroll_y: f32,
    pub home_content_height: f32,
    pub sort: ListSort,
    pub filter: ViewFilter,
    pub is_loading_dir: bool,
    pub search_text: String,
    pub search_active: bool,
    pub search_loading: bool,
    pub search_results_query: String,
    pub search_elapsed_ms: f64,
    pub status_message: String,
}

impl ExplorerTab {
    #[must_use]
    pub fn new(id: u64, initial_dir: PathBuf) -> Self {
        let is_home = wynx_core::is_home_path(&initial_dir);
        let is_options = wynx_core::is_options_path(&initial_dir);
        let status = if is_home {
            "Home".to_string()
        } else if is_options {
            "Options".to_string()
        } else if wynx_core::is_recycle_bin_path(&initial_dir) {
            "Loading Recycle Bin...".to_string()
        } else {
            format!("Loading {}", initial_dir.display())
        };
        Self {
            id,
            open_anim: 1.0,
            current_dir: initial_dir.clone(),
            history: vec![initial_dir],
            history_idx: 0,
            entries: Vec::new(),
            selected: HashSet::new(),
            focused_idx: None,
            selection_anchor: None,
            scroll_y: 0.0,
            target_scroll_y: 0.0,
            home_content_height: 0.0,
            sort: ListSort::NameAsc,
            filter: ViewFilter::All,
            is_loading_dir: !is_home && !is_options,
            search_text: String::new(),
            search_active: false,
            search_loading: false,
            search_results_query: String::new(),
            search_elapsed_ms: 0.0,
            status_message: status,
        }
    }

    #[must_use]
    pub fn title(&self) -> String {
        format_tab_title(&self.current_dir, self.search_active, &self.search_text)
    }
}

#[must_use]
pub fn format_tab_title(dir: &std::path::Path, search_active: bool, search_text: &str) -> String {
    let trimmed = search_text.trim();
    if search_active && !trimmed.is_empty() {
        return format!("Search: {trimmed}");
    }
    if wynx_core::is_home_path(dir) {
        return "Home".to_string();
    }
    if wynx_core::is_options_path(dir) {
        return "Options".to_string();
    }
    if wynx_core::is_recycle_bin_path(dir) {
        return "Recycle Bin".to_string();
    }
    dir.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            let s = dir.display().to_string();
            let trimmed_root = s.trim_end_matches('\\');
            if trimmed_root.is_empty() {
                s
            } else {
                format!("{trimmed_root}\\")
            }
        })
}

/// Complete mutable UI state for the explorer window.
pub struct ExplorerState {
    pub tabs: Vec<ExplorerTab>,
    pub closing_tabs: Vec<ClosingTab>,
    pub active_tab: usize,
    pub next_tab_id: u64,
    pub tab_active_anim_x: f32,
    pub tab_active_anim_w: f32,
    pub tab_active_target: Option<(f32, f32)>,
    pub tab_indicator_init: bool,
    pub tab_content_anim: f32,

    pub current_dir: PathBuf,
    pub history: Vec<PathBuf>,
    pub history_idx: usize,
    pub sidebar: Vec<SidebarLocation>,

    pub entries: Vec<ExplorerRow>,
    pub selected: HashSet<usize>,
    pub focused_idx: Option<usize>,
    pub selection_anchor: Option<usize>,
    pub hovered_idx: Option<usize>,

    pub scroll_y: f32,
    pub target_scroll_y: f32,
    pub home_content_height: f32,
    pub last_list_w: f32,
    pub row_height: f32,
    pub sort: ListSort,
    pub filter: ViewFilter,
    pub is_loading_dir: bool,

    pub finder_open: bool,
    pub finder_anim: f32,
    pub search_focused: bool,
    pub search_text: String,
    pub search_cursor: usize,
    pub search_sel_anchor: Option<usize>,
    pub search_active: bool,
    pub search_loading: bool,
    pub search_results_query: String,
    pub search_elapsed_ms: f64,
    pub service_connected: bool,

    pub view_menu_open: bool,
    pub view_menu_anim: f32,
    pub view_menu_anchor: Option<(f32, f32)>,

    pub show_inspector: bool,
    pub settings_open: bool,
    pub options_tab: OptionsTab,
    pub options_content_height: f32,
    pub options_subtab_anim: f32,
    pub options_pill_anim_x: f32,
    pub options_pill_anim_w: f32,
    pub options_pill_target: Option<(f32, f32)>,
    pub options_pill_init: bool,
    pub palette_open: bool,
    pub context_menu: Option<ContextMenuState>,
    pub confirm_delete_paths: Option<Vec<PathBuf>>,
    pub compress_modal: Option<CompressModalState>,

    // Smooth flowy transition states (frame-rate independent ease-out)
    pub modal_anim: f32,
    pub context_anim: f32,
    pub dock_hover_x: Option<f32>,
    pub dock_hover_anim_x: f32,
    pub dock_hover_alpha: f32,
    pub brand_hovered: bool,
    pub brand_hover_anim: f32,
    pub anim_accent: [f32; 3],
    pub anim_secondary: [f32; 3],
    pub anim_tint: [f32; 3],

    // Live interactive background shader states
    pub bg_time: f32,
    pub pointer_uv: [f32; 2],
    pub pointer_energy: f32,
    pub click_uv: [f32; 2],
    pub click_age: f32,

    pub config: AppConfig,
    pub system_is_dark: bool,
    pub dwm_dirty: bool,
    pub config_dirty: bool,

    pub active_slider: Option<SliderKind>,
    pub slider_tracks: Vec<SliderTrack>,
    pub active_resize: Option<ResizePanel>,
    pub sidebar_resize_rect: Option<crate::layout::RectPx>,
    pub inspector_resize_rect: Option<crate::layout::RectPx>,
    pub window_focused: bool,
    pub gpu_fallback_active: bool,
    pub slow_frame_streak: u8,
    pub last_frame_ms: f64,

    pub rename_active: Option<(usize, String)>,
    pub path_edit: Option<String>,
    pub clipboard: Option<(Vec<PathBuf>, bool /* is_cut */)>,
    pub status_message: String,

    pub mouse_pos: (f32, f32),
    pub hit_boxes: Vec<HitBox>,
    pub drag_state: Option<DragState>,
    pub force_copy_drag: bool,
    pub drop_targets: Vec<DropTargetHitBox>,
    /// Interactive rectangles inside the top titlebar excluded from `HTCAPTION` drag.
    pub caption_interactive_rects: Vec<[f32; 4]>,
}

impl ExplorerState {
    #[must_use]
    pub fn new(
        initial_dir: PathBuf,
        sidebar: Vec<SidebarLocation>,
        config: AppConfig,
        system_is_dark: bool,
    ) -> Self {
        let row_height = snap_4(
            (config.appearance.icon_size.clamp(16.0, 56.0) + config.features.row_density.padding_px())
                .max(32.0),
        );
        let init_accent = config.appearance.accent_rgb;
        let init_secondary = config.appearance.accent_secondary_rgb;
        let init_tint = config.appearance.tint_rgb;
        let show_inspector = config.features.show_inspector;
        let initial_tab = ExplorerTab::new(1, initial_dir.clone());
        Self {
            tabs: vec![initial_tab],
            closing_tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 2,
            tab_active_anim_x: 0.0,
            tab_active_anim_w: 0.0,
            tab_active_target: None,
            tab_indicator_init: false,
            tab_content_anim: 1.0,
            current_dir: initial_dir.clone(),
            history: vec![initial_dir],
            history_idx: 0,
            sidebar,
            entries: Vec::new(),
            selected: HashSet::new(),
            focused_idx: None,
            selection_anchor: None,
            hovered_idx: None,
            scroll_y: 0.0,
            target_scroll_y: 0.0,
            home_content_height: 0.0,
            last_list_w: 800.0,
            row_height,
            sort: ListSort::NameAsc,
            filter: ViewFilter::All,
            is_loading_dir: false,
            finder_open: false,
            finder_anim: 0.0,
            search_focused: false,
            search_text: String::new(),
            search_cursor: 0,
            search_sel_anchor: None,
            search_active: false,
            search_loading: false,
            search_results_query: String::new(),
            search_elapsed_ms: 0.0,
            service_connected: false,
            view_menu_open: false,
            view_menu_anim: 0.0,
            view_menu_anchor: None,
            show_inspector,
            settings_open: false,
            options_tab: OptionsTab::Appearance,
            options_content_height: 0.0,
            options_subtab_anim: 1.0,
            options_pill_anim_x: 0.0,
            options_pill_anim_w: 0.0,
            options_pill_target: None,
            options_pill_init: false,
            palette_open: false,
            context_menu: None,
            confirm_delete_paths: None,
            compress_modal: None,
            modal_anim: 0.0,
            context_anim: 0.0,
            dock_hover_x: None,
            dock_hover_anim_x: 0.0,
            dock_hover_alpha: 0.0,
            brand_hovered: false,
            brand_hover_anim: 0.0,
            anim_accent: init_accent,
            anim_secondary: init_secondary,
            anim_tint: init_tint,
            bg_time: 0.0,
            pointer_uv: [0.5, 0.5],
            pointer_energy: 0.0,
            click_uv: [0.5, 0.5],
            click_age: 99.0,
            config,
            system_is_dark,
            dwm_dirty: false,
            config_dirty: false,
            active_slider: None,
            slider_tracks: Vec::with_capacity(8),
            active_resize: None,
            sidebar_resize_rect: None,
            inspector_resize_rect: None,
            window_focused: true,
            gpu_fallback_active: false,
            slow_frame_streak: 0,
            last_frame_ms: 0.0,
            rename_active: None,
            path_edit: None,
            clipboard: None,
            status_message: "Ready".into(),
            mouse_pos: (0.0, 0.0),
            hit_boxes: Vec::with_capacity(96),
            drag_state: None,
            force_copy_drag: false,
            drop_targets: Vec::with_capacity(48),
            caption_interactive_rects: Vec::with_capacity(24),
        }
    }

    /// Snapshots active view fields back into `self.tabs[self.active_tab]`.
    pub fn sync_active_tab_from_state(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.current_dir = self.current_dir.clone();
            tab.history = self.history.clone();
            tab.history_idx = self.history_idx;
            tab.entries = self.entries.clone();
            tab.selected = self.selected.clone();
            tab.focused_idx = self.focused_idx;
            tab.selection_anchor = self.selection_anchor;
            tab.scroll_y = self.scroll_y;
            tab.target_scroll_y = self.target_scroll_y;
            tab.home_content_height = self.home_content_height;
            tab.sort = self.sort;
            tab.filter = self.filter;
            tab.is_loading_dir = self.is_loading_dir;
            tab.search_text = self.search_text.clone();
            tab.search_active = self.search_active;
            tab.search_loading = self.search_loading;
            tab.search_results_query = self.search_results_query.clone();
            tab.search_elapsed_ms = self.search_elapsed_ms;
            tab.status_message = self.status_message.clone();
        }
    }

    /// Restores active view fields from `self.tabs[self.active_tab]`.
    pub fn load_active_tab_into_state(&mut self) {
        if let Some(tab) = self.tabs.get(self.active_tab).cloned() {
            self.current_dir = tab.current_dir;
            self.history = tab.history;
            self.history_idx = tab.history_idx;
            self.entries = tab.entries;
            self.selected = tab.selected;
            self.focused_idx = tab.focused_idx;
            self.selection_anchor = tab.selection_anchor;
            self.scroll_y = tab.scroll_y;
            self.target_scroll_y = tab.target_scroll_y;
            self.home_content_height = tab.home_content_height;
            self.sort = tab.sort;
            self.filter = tab.filter;
            self.is_loading_dir = tab.is_loading_dir;
            self.search_text = tab.search_text;
            self.search_active = tab.search_active;
            self.search_loading = tab.search_loading;
            self.search_results_query = tab.search_results_query;
            self.search_elapsed_ms = tab.search_elapsed_ms;
            self.status_message = tab.status_message;
            self.hovered_idx = None;
            self.rename_active = None;
            self.path_edit = None;
            self.search_focused = false;
            self.context_menu = None;
        }
    }

    /// Switches to tab `idx`, preserving the outgoing tab state. Returns `true` if changed.
    pub fn switch_to_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return false;
        }
        self.sync_active_tab_from_state();
        self.active_tab = idx;
        self.load_active_tab_into_state();
        if !self.config.appearance.reduced_motion {
            self.tab_content_anim = 0.28;
        }
        true
    }

    /// Opens a new tab at `dir` and switches to it, returning its index.
    pub fn add_tab(&mut self, dir: PathBuf) -> usize {
        self.sync_active_tab_from_state();
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = ExplorerTab::new(id, dir);
        if !self.config.appearance.reduced_motion {
            tab.open_anim = 0.08;
            self.tab_content_anim = 0.20;
        }
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.load_active_tab_into_state();
        self.active_tab
    }

    /// Closes tab `idx`. If it's the last remaining tab, resets it to Home instead.
    /// Returns `true` if the active view changed.
    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        if self.tabs.len() == 1 {
            let home = PathBuf::from(wynx_core::HOME_SENTINEL);
            if !wynx_core::is_home_path(&self.current_dir) || self.search_active {
                let id = self.tabs[0].id;
                self.tabs[0] = ExplorerTab::new(id, home);
                self.load_active_tab_into_state();
                if !self.config.appearance.reduced_motion {
                    self.tab_content_anim = 0.28;
                }
                return true;
            }
            return false;
        }
        self.sync_active_tab_from_state();
        let removed = self.tabs.remove(idx);
        if !self.config.appearance.reduced_motion {
            self.closing_tabs.push(ClosingTab {
                index: idx,
                title: removed.title(),
                is_home: wynx_core::is_home_path(&removed.current_dir) && !removed.search_active,
                is_trash: wynx_core::is_recycle_bin_path(&removed.current_dir)
                    && !removed.search_active,
                is_search: removed.search_active,
                anim: removed.open_anim.max(0.16),
            });
            self.tab_content_anim = 0.28;
        }
        if self.active_tab > idx || self.active_tab >= self.tabs.len() {
            self.active_tab = self.active_tab.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.load_active_tab_into_state();
        true
    }

    #[must_use]
    pub fn tab_display_title(&self, idx: usize) -> String {
        if idx == self.active_tab {
            format_tab_title(&self.current_dir, self.search_active, &self.search_text)
        } else {
            self.tabs
                .get(idx)
                .map_or_else(|| "Tab".to_string(), ExplorerTab::title)
        }
    }

    #[must_use]
    pub fn tab_dir(&self, idx: usize) -> Option<&std::path::Path> {
        if idx == self.active_tab {
            Some(self.current_dir.as_path())
        } else {
            self.tabs.get(idx).map(|t| t.current_dir.as_path())
        }
    }

    #[must_use]
    pub fn drop_target_at(&self, mx: f32, my: f32) -> Option<&DropTargetHitBox> {
        self.drop_targets.iter().rev().find(|d| d.contains(mx, my))
    }

    #[must_use]
    pub fn active_drop_target(&self) -> Option<&DropTargetHitBox> {
        if self.drag_state.is_none() {
            return None;
        }
        let (mx, my) = self.mouse_pos;
        self.drop_target_at(mx, my)
    }

    #[must_use]
    pub fn is_home(&self) -> bool {
        !self.search_active && wynx_core::is_home_path(&self.current_dir)
    }

    #[must_use]
    pub fn is_options(&self) -> bool {
        !self.search_active && wynx_core::is_options_path(&self.current_dir)
    }

    #[must_use]
    pub fn is_recycle_bin(&self) -> bool {
        !self.search_active && wynx_core::is_recycle_bin_path(&self.current_dir)
    }

    #[must_use]
    pub fn view_metrics(&self, body_x: f32, body_w: f32) -> ViewLayoutMetrics {
        let zoom = (self.config.appearance.icon_size / 20.0).clamp(0.75, 2.50);
        let avail = (body_w - 24.0).max(160.0);
        let make_grid = |icon_sz: f32, min_cw: f32, extra_h: f32, gap_x: f32, gap_y: f32| {
            let cols = ((avail + gap_x) / (min_cw + gap_x)).floor().max(1.0) as usize;
            let cell_w =
                ((avail - gap_x * (cols.saturating_sub(1) as f32)) / cols as f32).max(min_cw * 0.78);
            ViewLayoutMetrics {
                cols,
                cell_w,
                cell_h: icon_sz + extra_h,
                icon_sz,
                gap_x,
                gap_y,
                start_x: body_x + 8.0,
                show_column_header: false,
            }
        };

        match self.config.features.view_mode {
            ViewMode::ExtraLargeIcons => {
                let icon_sz = (84.0 * (0.85 + 0.15 * zoom)).clamp(64.0, 128.0);
                make_grid(icon_sz, (icon_sz + 44.0).clamp(112.0, 180.0), 48.0, 12.0, 12.0)
            }
            ViewMode::LargeIcons => {
                let icon_sz = (56.0 * (0.85 + 0.15 * zoom)).clamp(44.0, 96.0);
                make_grid(icon_sz, (icon_sz + 38.0).clamp(88.0, 148.0), 42.0, 10.0, 10.0)
            }
            ViewMode::MediumIcons => {
                let icon_sz = (38.0 * (0.85 + 0.15 * zoom)).clamp(30.0, 68.0);
                make_grid(icon_sz, (icon_sz + 34.0).clamp(72.0, 120.0), 36.0, 8.0, 8.0)
            }
            ViewMode::SmallIcons => {
                let icon_sz = (18.0 * (0.85 + 0.15 * zoom)).clamp(14.0, 32.0);
                make_grid(icon_sz, 186.0, 14.0_f32.max(32.0 - icon_sz), 8.0, 4.0)
            }
            ViewMode::List => {
                let icon_sz = (20.0 * (0.85 + 0.15 * zoom)).clamp(16.0, 36.0);
                make_grid(icon_sz, 232.0, 14.0_f32.max(32.0 - icon_sz), 8.0, 4.0)
            }
            ViewMode::Details => ViewLayoutMetrics {
                cols: 1,
                cell_w: (body_w - 12.0).max(40.0),
                cell_h: self.row_height,
                icon_sz: self.config.appearance.icon_size.clamp(14.0, 72.0),
                gap_x: 0.0,
                gap_y: 0.0,
                start_x: body_x,
                show_column_header: true,
            },
            ViewMode::Tiles => {
                let icon_sz = (38.0 * (0.85 + 0.15 * zoom)).clamp(28.0, 56.0);
                make_grid(icon_sz, 252.0, 22.0_f32.max(58.0 - icon_sz), 10.0, 8.0)
            }
            ViewMode::Content => {
                let icon_sz = (34.0 * (0.85 + 0.15 * zoom)).clamp(26.0, 54.0);
                ViewLayoutMetrics {
                    cols: 1,
                    cell_w: (body_w - 16.0).max(160.0),
                    cell_h: (icon_sz + 24.0).max(56.0),
                    icon_sz,
                    gap_x: 0.0,
                    gap_y: 4.0,
                    start_x: body_x + 4.0,
                    show_column_header: false,
                }
            }
        }
    }

    pub fn max_scroll(&self, list_height: f32) -> f32 {
        let total_h = if self.is_home() {
            self.home_content_height
        } else if self.is_options() {
            self.options_content_height
        } else {
            let m = self.view_metrics(0.0, self.last_list_w);
            let rows = self.entries.len().div_ceil(m.cols.max(1));
            rows as f32 * (m.cell_h + m.gap_y)
        };
        (total_h - list_height + 70.0).max(0.0)
    }

    pub fn clamp_scroll(&mut self, list_height: f32) {
        let max = self.max_scroll(list_height);
        self.target_scroll_y = self.target_scroll_y.clamp(0.0, max);
        if self.config.appearance.reduced_motion {
            self.scroll_y = self.target_scroll_y;
        } else {
            self.scroll_y = self.scroll_y.clamp(0.0, max);
        }
    }

    /// Advances smooth scroll interpolation when Reduced Motion is disabled; returns `true` if still animating.
    pub fn step_scroll(&mut self, list_height: f32) -> bool {
        self.step_animations(1.0 / 60.0, list_height)
    }

    /// Advances all flowy UI transitions (scroll, modals, context menu, dock hover glide, and color morphing).
    /// Returns `true` if any transition is still in progress.
    pub fn step_animations(&mut self, dt_secs: f32, list_height: f32) -> bool {
        let dt = dt_secs.clamp(0.001, 0.05);
        let max = self.max_scroll(list_height);
        self.target_scroll_y = self.target_scroll_y.clamp(0.0, max);

        let reduced = self.config.appearance.reduced_motion;
        if reduced {
            self.scroll_y = self.target_scroll_y;
            self.modal_anim = if self.settings_open
                || self.palette_open
                || self.confirm_delete_paths.is_some()
                || self.compress_modal.is_some()
            {
                1.0
            } else {
                0.0
            };
            self.context_anim = if self.context_menu.is_some() { 1.0 } else { 0.0 };
            self.finder_anim = if self.finder_open { 1.0 } else { 0.0 };
            self.view_menu_anim = if self.view_menu_open { 1.0 } else { 0.0 };
            if let Some(hx) = self.dock_hover_x {
                self.dock_hover_anim_x = hx;
                self.dock_hover_alpha = 1.0;
            } else {
                self.dock_hover_alpha = 0.0;
            }
            self.brand_hover_anim = if self.brand_hovered { 1.0 } else { 0.0 };
            self.anim_accent = self.config.appearance.accent_rgb;
            self.anim_secondary = self.config.appearance.accent_secondary_rgb;
            self.anim_tint = self.config.appearance.tint_rgb;
            for t in &mut self.tabs {
                t.open_anim = 1.0;
            }
            self.closing_tabs.clear();
            if let Some((tx, tw)) = self.tab_active_target {
                self.tab_active_anim_x = tx;
                self.tab_active_anim_w = tw;
                self.tab_indicator_init = true;
            }
            if let Some((ox, ow)) = self.options_pill_target {
                self.options_pill_anim_x = ox;
                self.options_pill_anim_w = ow;
                self.options_pill_init = true;
            }
            self.options_subtab_anim = 1.0;
            self.tab_content_anim = 1.0;
            return false;
        }

        let mut active = false;

        // 1. Flowy list scroll
        let diff = self.target_scroll_y - self.scroll_y;
        if diff.abs() < 0.35 {
            self.scroll_y = self.target_scroll_y;
        } else {
            let k = 1.0 - (-18.0 * dt).exp();
            self.scroll_y += diff * k;
            active = true;
        }

        // 2. Modal open fade + slide
        let modal_target = if self.settings_open
            || self.palette_open
            || self.confirm_delete_paths.is_some()
            || self.compress_modal.is_some()
        {
            1.0
        } else {
            0.0
        };
        if (modal_target - self.modal_anim).abs() < 0.01 {
            self.modal_anim = modal_target;
        } else {
            let k = 1.0 - (-18.0 * dt).exp();
            self.modal_anim += (modal_target - self.modal_anim) * k;
            active = true;
        }

        // 3. Context menu, View menu & Spotlight Finder glides
        let ctx_target = if self.context_menu.is_some() { 1.0 } else { 0.0 };
        if (ctx_target - self.context_anim).abs() < 0.01 {
            self.context_anim = ctx_target;
        } else {
            let k = 1.0 - (-22.0 * dt).exp();
            self.context_anim += (ctx_target - self.context_anim) * k;
            active = true;
        }

        let view_target = if self.view_menu_open { 1.0 } else { 0.0 };
        if (view_target - self.view_menu_anim).abs() < 0.01 {
            self.view_menu_anim = view_target;
        } else {
            let k = 1.0 - (-22.0 * dt).exp();
            self.view_menu_anim += (view_target - self.view_menu_anim) * k;
            active = true;
        }

        let finder_target = if self.finder_open { 1.0 } else { 0.0 };
        if (finder_target - self.finder_anim).abs() < 0.008 {
            self.finder_anim = finder_target;
        } else {
            let kf = 1.0 - (-15.0 * dt).exp();
            self.finder_anim += (finder_target - self.finder_anim) * kf;
            active = true;
        }

        // 4. Dock hover capsule glide
        match self.dock_hover_x {
            Some(tx) => {
                if self.dock_hover_alpha <= 0.05 {
                    self.dock_hover_anim_x = tx;
                }
                if (tx - self.dock_hover_anim_x).abs() < 0.5 {
                    self.dock_hover_anim_x = tx;
                } else {
                    let kx = 1.0 - (-24.0 * dt).exp();
                    self.dock_hover_anim_x += (tx - self.dock_hover_anim_x) * kx;
                    active = true;
                }
                if (1.0 - self.dock_hover_alpha).abs() < 0.01 {
                    self.dock_hover_alpha = 1.0;
                } else {
                    let ka = 1.0 - (-20.0 * dt).exp();
                    self.dock_hover_alpha += (1.0 - self.dock_hover_alpha) * ka;
                    active = true;
                }
            }
            None => {
                if self.dock_hover_alpha < 0.01 {
                    self.dock_hover_alpha = 0.0;
                } else {
                    let ka = 1.0 - (-16.0 * dt).exp();
                    self.dock_hover_alpha += (0.0 - self.dock_hover_alpha) * ka;
                    active = true;
                }
            }
        }

        // 4b. Top-left Brand Logo hover lift & glow bloom
        let brand_target = if self.brand_hovered { 1.0 } else { 0.0 };
        if (brand_target - self.brand_hover_anim).abs() < 0.01 {
            self.brand_hover_anim = brand_target;
        } else {
            let kb = 1.0 - (-20.0 * dt).exp();
            self.brand_hover_anim += (brand_target - self.brand_hover_anim) * kb;
            active = true;
        }

        // 5. Color & accent morphing
        let kc = 1.0 - (-12.0 * dt).exp();
        active |= step_rgb(&mut self.anim_accent, self.config.appearance.accent_rgb, kc);
        active |= step_rgb(
            &mut self.anim_secondary,
            self.config.appearance.accent_secondary_rgb,
            kc,
        );
        active |= step_rgb(&mut self.anim_tint, self.config.appearance.tint_rgb, kc);

        // 5b. Flowy tab open / close / active indicator / content fade transitions
        let k_tab = 1.0 - (-18.0 * dt).exp();
        for t in &mut self.tabs {
            if (1.0 - t.open_anim).abs() < 0.008 {
                t.open_anim = 1.0;
            } else {
                t.open_anim += (1.0 - t.open_anim) * k_tab;
                active = true;
            }
        }
        if !self.closing_tabs.is_empty() {
            let k_close = 1.0 - (-20.0 * dt).exp();
            for ct in &mut self.closing_tabs {
                ct.anim += (0.0 - ct.anim) * k_close;
            }
            self.closing_tabs.retain(|ct| ct.anim > 0.02);
            if !self.closing_tabs.is_empty() {
                active = true;
            }
        }
        if let Some((tx, tw)) = self.tab_active_target {
            if !self.tab_indicator_init {
                self.tab_active_anim_x = tx;
                self.tab_active_anim_w = tw;
                self.tab_indicator_init = true;
            } else {
                let k_glide = 1.0 - (-22.0 * dt).exp();
                let dx = tx - self.tab_active_anim_x;
                let dw = tw - self.tab_active_anim_w;
                if dx.abs() < 0.4 {
                    self.tab_active_anim_x = tx;
                } else {
                    self.tab_active_anim_x += dx * k_glide;
                    active = true;
                }
                if dw.abs() < 0.4 {
                    self.tab_active_anim_w = tw;
                } else {
                    self.tab_active_anim_w += dw * k_glide;
                    active = true;
                }
            }
        }
        if (1.0 - self.tab_content_anim).abs() < 0.01 {
            self.tab_content_anim = 1.0;
        } else {
            self.tab_content_anim += (1.0 - self.tab_content_anim) * k_tab;
            active = true;
        }

        // 5c. Dedicated Options tab sub-navigation pill & content glide
        if (1.0 - self.options_subtab_anim).abs() < 0.008 {
            self.options_subtab_anim = 1.0;
        } else {
            self.options_subtab_anim += (1.0 - self.options_subtab_anim) * k_tab;
            active = true;
        }
        if let Some((ox, ow)) = self.options_pill_target {
            if !self.options_pill_init {
                self.options_pill_anim_x = ox;
                self.options_pill_anim_w = ow;
                self.options_pill_init = true;
            } else {
                let k_glide = 1.0 - (-22.0 * dt).exp();
                let dx = ox - self.options_pill_anim_x;
                let dw = ow - self.options_pill_anim_w;
                if dx.abs() < 0.4 {
                    self.options_pill_anim_x = ox;
                } else {
                    self.options_pill_anim_x += dx * k_glide;
                    active = true;
                }
                if dw.abs() < 0.4 {
                    self.options_pill_anim_w = ow;
                } else {
                    self.options_pill_anim_w += dw * k_glide;
                    active = true;
                }
            }
        }

        // 6. Live interactive background clock, cursor energy decay & click shockwaves
        let animate_clock = self.config.appearance.glowing_gradient_borders
            || (self.config.appearance.interactive_background
                && (!matches!(
                    self.config.appearance.background_style,
                    BackgroundStyle::CustomImage
                ) || self.config.appearance.background_image.is_none()));
        if animate_clock && self.window_focused {
            self.bg_time += dt;
            active = true;
        }
        if self.config.appearance.interactive_background {
            if self.pointer_energy > 0.01 {
                self.pointer_energy *= (-4.5 * dt).exp();
                active = true;
            } else {
                self.pointer_energy = 0.0;
            }
            if self.click_age < 1.65 {
                self.click_age += dt;
                active = true;
            }
        }

        active
    }

    pub fn ensure_visible(&mut self, idx: usize, list_height: f32) {
        let m = self.view_metrics(0.0, self.last_list_w);
        let row_idx = idx / m.cols.max(1);
        let pitch = m.cell_h + m.gap_y;
        let top = row_idx as f32 * pitch;
        let bot = top + m.cell_h;
        if top < self.target_scroll_y {
            self.target_scroll_y = top;
        } else if bot > self.target_scroll_y + (list_height - 76.0).max(pitch) {
            self.target_scroll_y = (bot - (list_height - 76.0).max(pitch)).max(0.0);
        }
        if self.config.appearance.reduced_motion {
            self.scroll_y = self.target_scroll_y;
        }
    }

    pub fn apply_slider_value(&mut self, kind: SliderKind, val: f32) {
        let app = &mut self.config.appearance;
        match kind {
            SliderKind::BlurRadius => app.blur_radius = val.clamp(0.0, 2.5),
            SliderKind::Opacity => app.opacity = val.clamp(0.15, 0.92),
            SliderKind::Refraction => app.refraction_intensity = val.clamp(0.0, 32.0),
            SliderKind::Specular => app.specular_brightness = val.clamp(0.0, 0.90),
            SliderKind::ChromaticAberration => app.chromatic_aberration = val.clamp(0.0, 4.0),
            SliderKind::Contrast => app.surface_contrast = val.clamp(0.85, 1.35),
            SliderKind::AccentIntensity => app.accent_intensity = val.clamp(0.35, 1.60),
            SliderKind::BorderGlowIntensity => app.border_glow_intensity = val.clamp(0.15, 1.60),
            SliderKind::BgImageDim => app.background_image_dim = val.clamp(0.0, 0.80),
        }
        self.config_dirty = true;
    }

    pub fn recalc_row_height(&mut self) {
        let pad = self.config.features.row_density.padding_px();
        self.row_height = snap_4((self.config.appearance.icon_size + pad).max(32.0));
    }

    pub fn adjust_icon_size(&mut self, delta: f32) -> f32 {
        let next = (self.config.appearance.icon_size + delta).clamp(14.0, 72.0);
        self.config.appearance.icon_size = next;
        self.recalc_row_height();
        self.config_dirty = true;
        next
    }

    pub fn reset_icon_size(&mut self) -> f32 {
        self.config.appearance.icon_size = 20.0;
        self.recalc_row_height();
        self.config_dirty = true;
        20.0
    }

    pub fn apply_setting_action(&mut self, action: SettingAction) {
        match action {
            SettingAction::SetOptionsTab(tab) => {
                if self.options_tab != tab {
                    self.options_tab = tab;
                    if !self.config.appearance.reduced_motion {
                        self.options_subtab_anim = 0.0;
                    }
                    self.scroll_y = 0.0;
                    self.target_scroll_y = 0.0;
                }
                return;
            }
            SettingAction::SetTheme(t) => {
                let app = &mut self.config.appearance;
                app.theme = t;
                if !app.is_dark(self.system_is_dark) && app.tint_rgb[0] < 0.3 {
                    app.tint_rgb = [0.93, 0.95, 0.98];
                } else if app.is_dark(self.system_is_dark) && app.tint_rgb[0] > 0.7 {
                    app.tint_rgb = [0.09, 0.11, 0.17];
                }
                self.dwm_dirty = true;
            }
            SettingAction::SetPalette(p) => {
                self.config.appearance.apply_preset(p);
                self.dwm_dirty = true;
            }
            SettingAction::SetBackdrop(b) => {
                self.config.appearance.backdrop = b;
                self.dwm_dirty = true;
            }
            SettingAction::SetBackgroundStyle(style) => {
                self.config.appearance.background_style = style;
            }
            SettingAction::BrowseBackgroundImage | SettingAction::MatchAccentFromBackground => {
                return
            }
            SettingAction::ToggleAutoAccentFromBg => {
                self.config.appearance.auto_accent_from_background =
                    !self.config.appearance.auto_accent_from_background;
            }
            SettingAction::ClearBackgroundImage => {
                self.config.appearance.background_image = None;
                if self.config.appearance.background_style == BackgroundStyle::CustomImage {
                    self.config.appearance.background_style = BackgroundStyle::SteppedWaves;
                }
            }
            SettingAction::ToggleInteractiveBackground => {
                self.config.appearance.interactive_background =
                    !self.config.appearance.interactive_background;
            }
            SettingAction::SetAccent(rgb) => {
                self.config.appearance.accent_rgb = rgb;
                self.config.appearance.palette = ColorPalettePreset::Custom;
            }
            SettingAction::SetSecondaryAccent(rgb) => {
                self.config.appearance.accent_secondary_rgb = rgb;
                self.config.appearance.palette = ColorPalettePreset::Custom;
            }
            SettingAction::SetTint(rgb) => {
                self.config.appearance.tint_rgb = rgb;
                self.config.appearance.palette = ColorPalettePreset::Custom;
            }
            SettingAction::ToggleWaveAccentGlow => {
                self.config.appearance.wave_accent_glow = !self.config.appearance.wave_accent_glow;
            }
            SettingAction::ToggleAccentChromeBorders => {
                self.config.appearance.accent_chrome_borders =
                    !self.config.appearance.accent_chrome_borders;
            }
            SettingAction::ToggleGlowingBorders => {
                self.config.appearance.glowing_gradient_borders =
                    !self.config.appearance.glowing_gradient_borders;
            }
            SettingAction::SetBorderGlowStyle(style) => {
                self.config.appearance.border_glow_style = style;
                self.config.appearance.glowing_gradient_borders = true;
            }
            SettingAction::ToggleReducedTransparency => {
                self.config.appearance.reduced_transparency =
                    !self.config.appearance.reduced_transparency;
            }
            SettingAction::ToggleReducedMotion => {
                self.config.appearance.reduced_motion = !self.config.appearance.reduced_motion;
            }
            SettingAction::ToggleAutoGpuFallback => {
                self.config.appearance.auto_gpu_fallback =
                    !self.config.appearance.auto_gpu_fallback;
                if !self.config.appearance.auto_gpu_fallback {
                    self.gpu_fallback_active = false;
                    self.slow_frame_streak = 0;
                }
            }
            SettingAction::ToggleShowHidden => {
                self.config.features.show_hidden = !self.config.features.show_hidden;
                self.status_message = if self.config.features.show_hidden {
                    "Showing hidden files".to_string()
                } else {
                    "Hiding hidden files".to_string()
                };
                for (idx, tab) in self.tabs.iter_mut().enumerate() {
                    if idx != self.active_tab
                        && !tab.search_active
                        && !wynx_core::is_home_path(&tab.current_dir)
                        && !wynx_core::is_options_path(&tab.current_dir)
                    {
                        tab.entries.clear();
                        tab.is_loading_dir = true;
                    }
                }
            }
            SettingAction::ToggleShowExtensions => {
                self.config.features.show_extensions = !self.config.features.show_extensions;
            }
            SettingAction::ToggleUseRecycleBin => {
                self.config.features.use_recycle_bin = !self.config.features.use_recycle_bin;
            }
            SettingAction::ToggleConfirmPermanentDelete => {
                self.config.features.confirm_permanent_delete =
                    !self.config.features.confirm_permanent_delete;
            }
            SettingAction::ToggleShowDockLabels => {
                self.config.features.show_dock_labels = !self.config.features.show_dock_labels;
            }
            SettingAction::CycleRowDensity => {
                self.config.features.row_density = self.config.features.row_density.next();
                self.recalc_row_height();
            }
            SettingAction::SetViewMode(mode) => {
                self.config.features.view_mode = mode;
                self.view_menu_open = false;
                self.scroll_y = 0.0;
                self.target_scroll_y = 0.0;
                self.status_message = format!("View: {}", mode.label());
            }
            SettingAction::AdjustIconSize(delta) => {
                let _ = self.adjust_icon_size(delta);
            }
            SettingAction::ResetDefaults => {
                self.config.appearance = Default::default();
                self.config.features = Default::default();
                self.show_inspector = self.config.features.show_inspector;
                self.recalc_row_height();
                self.gpu_fallback_active = false;
                self.slow_frame_streak = 0;
                self.dwm_dirty = true;
            }
        }
        self.config_dirty = true;
    }

    #[must_use]
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        let mut idxs: Vec<usize> = self.selected.iter().copied().collect();
        idxs.sort_unstable();
        idxs.into_iter()
            .filter_map(|i| self.entries.get(i).map(|r| r.full_path.clone()))
            .collect()
    }

    pub fn sync_search_cursor_bounds(&mut self) {
        let len = self.search_text.len();
        let clamp_boundary = |idx: usize| -> usize {
            let mut p = idx.min(len);
            while p > 0 && !self.search_text.is_char_boundary(p) {
                p -= 1;
            }
            p
        };
        self.search_cursor = clamp_boundary(self.search_cursor);
        self.search_sel_anchor = self
            .search_sel_anchor
            .map(clamp_boundary)
            .filter(|&a| a != self.search_cursor);
    }

    #[must_use]
    pub fn search_selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.search_sel_anchor?;
        let cur = self.search_cursor.min(self.search_text.len());
        let anc = anchor.min(self.search_text.len());
        if cur == anc {
            None
        } else {
            Some((cur.min(anc), cur.max(anc)))
        }
    }

    #[must_use]
    pub fn search_selected_text(&self) -> Option<&str> {
        let (lo, hi) = self.search_selection_range()?;
        self.search_text.get(lo..hi)
    }

    pub fn search_select_all(&mut self) {
        if self.search_text.is_empty() {
            self.search_cursor = 0;
            self.search_sel_anchor = None;
        } else {
            self.search_sel_anchor = Some(0);
            self.search_cursor = self.search_text.len();
        }
    }

    pub fn search_move_cursor(&mut self, new_pos: usize, extend_sel: bool) {
        self.sync_search_cursor_bounds();
        let len = self.search_text.len();
        let mut target = new_pos.min(len);
        while target > 0 && !self.search_text.is_char_boundary(target) {
            target -= 1;
        }
        if extend_sel {
            if self.search_sel_anchor.is_none() {
                self.search_sel_anchor = Some(self.search_cursor);
            }
            self.search_cursor = target;
            if self.search_sel_anchor == Some(self.search_cursor) {
                self.search_sel_anchor = None;
            }
        } else {
            self.search_cursor = target;
            self.search_sel_anchor = None;
        }
    }

    pub fn search_step_char(&mut self, delta: isize, extend_sel: bool) {
        self.sync_search_cursor_bounds();
        if !extend_sel {
            if let Some((lo, hi)) = self.search_selection_range() {
                self.search_cursor = if delta < 0 { lo } else { hi };
                self.search_sel_anchor = None;
                return;
            }
        }
        let target = if delta < 0 {
            self.search_text[..self.search_cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(idx, _)| idx)
        } else if delta > 0 {
            self.search_text[self.search_cursor..]
                .chars()
                .next()
                .map_or(self.search_text.len(), |ch| self.search_cursor + ch.len_utf8())
        } else {
            self.search_cursor
        };
        self.search_move_cursor(target, extend_sel);
    }

    pub fn search_step_word(&mut self, forward: bool, extend_sel: bool) {
        self.sync_search_cursor_bounds();
        let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        let target = if !forward {
            let mut idx = self.search_cursor;
            while idx > 0 {
                if let Some((prev, ch)) = self.search_text[..idx].char_indices().next_back() {
                    if !is_word(ch) {
                        idx = prev;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            while idx > 0 {
                if let Some((prev, ch)) = self.search_text[..idx].char_indices().next_back() {
                    if is_word(ch) {
                        idx = prev;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            idx
        } else {
            let mut idx = self.search_cursor;
            while idx < self.search_text.len() {
                if let Some(ch) = self.search_text[idx..].chars().next() {
                    if !is_word(ch) {
                        idx += ch.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            while idx < self.search_text.len() {
                if let Some(ch) = self.search_text[idx..].chars().next() {
                    if is_word(ch) {
                        idx += ch.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            idx
        };
        self.search_move_cursor(target, extend_sel);
    }

    pub fn search_insert_str(&mut self, s: &str) {
        self.sync_search_cursor_bounds();
        if let Some((lo, hi)) = self.search_selection_range() {
            self.search_text.replace_range(lo..hi, s);
            self.search_cursor = lo + s.len();
        } else {
            self.search_text.insert_str(self.search_cursor, s);
            self.search_cursor += s.len();
        }
        self.search_sel_anchor = None;
    }

    pub fn search_backspace(&mut self, word: bool) {
        self.sync_search_cursor_bounds();
        if let Some((lo, hi)) = self.search_selection_range() {
            self.search_text.drain(lo..hi);
            self.search_cursor = lo;
            self.search_sel_anchor = None;
            return;
        }
        if self.search_cursor == 0 {
            return;
        }
        let end = self.search_cursor;
        if word {
            self.search_step_word(false, false);
        } else {
            self.search_step_char(-1, false);
        }
        let start = self.search_cursor;
        if start < end {
            self.search_text.drain(start..end);
        }
        self.search_sel_anchor = None;
    }

    pub fn search_delete_forward(&mut self, word: bool) {
        self.sync_search_cursor_bounds();
        if let Some((lo, hi)) = self.search_selection_range() {
            self.search_text.drain(lo..hi);
            self.search_cursor = lo;
            self.search_sel_anchor = None;
            return;
        }
        if self.search_cursor >= self.search_text.len() {
            return;
        }
        let start = self.search_cursor;
        if word {
            self.search_step_word(true, false);
        } else {
            self.search_step_char(1, false);
        }
        let end = self.search_cursor;
        if end > start {
            self.search_text.drain(start..end);
            self.search_cursor = start;
        }
        self.search_sel_anchor = None;
    }

    pub fn clear_search_input(&mut self) {
        self.search_text.clear();
        self.search_cursor = 0;
        self.search_sel_anchor = None;
        self.search_loading = false;
        self.search_results_query.clear();
    }
}

#[inline]
fn step_rgb(cur: &mut [f32; 3], target: [f32; 3], k: f32) -> bool {
    let mut moved = false;
    for i in 0..3 {
        let d = target[i] - cur[i];
        if d.abs() < 0.002 {
            cur[i] = target[i];
        } else {
            cur[i] += d * k;
            moved = true;
        }
    }
    moved
}

#[inline]
#[must_use]
fn snap_4(v: f32) -> f32 {
    (v / 4.0).round() * 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_add_switch_and_close_preserve_state() {
        let mut st = ExplorerState::new(
            PathBuf::from(wynx_core::HOME_SENTINEL),
            Vec::new(),
            AppConfig::default(),
            true,
        );
        assert_eq!(st.tabs.len(), 1);
        assert_eq!(st.tab_display_title(0), "Home");

        let t1 = st.add_tab(PathBuf::from("C:\\Windows"));
        assert_eq!(t1, 1);
        assert_eq!(st.active_tab, 1);
        assert_eq!(st.tab_display_title(1), "Windows");

        st.scroll_y = 140.0;
        assert!(st.switch_to_tab(0));
        assert_eq!(st.active_tab, 0);
        assert_eq!(st.scroll_y, 0.0);

        assert!(st.switch_to_tab(1));
        assert_eq!(st.scroll_y, 140.0);

        assert!(st.close_tab(1));
        assert_eq!(st.tabs.len(), 1);
        assert_eq!(st.active_tab, 0);
        assert_eq!(st.tab_display_title(0), "Home");
    }

    #[test]
    fn toggle_show_hidden_updates_flag_and_status() {
        let mut st = ExplorerState::new(
            PathBuf::from(wynx_core::HOME_SENTINEL),
            Vec::new(),
            AppConfig::default(),
            true,
        );
        let initial = st.config.features.show_hidden;
        st.apply_setting_action(SettingAction::ToggleShowHidden);
        assert_eq!(st.config.features.show_hidden, !initial);
        assert_eq!(
            st.status_message,
            if st.config.features.show_hidden {
                "Showing hidden files"
            } else {
                "Hiding hidden files"
            }
        );
        st.apply_setting_action(SettingAction::ToggleShowHidden);
        assert_eq!(st.config.features.show_hidden, initial);
    }

    #[test]
    fn view_mode_updates_config_and_layout_metrics() {
        let mut st = ExplorerState::new(
            PathBuf::from(wynx_core::HOME_SENTINEL),
            Vec::new(),
            AppConfig::default(),
            true,
        );
        st.view_menu_open = true;
        st.apply_setting_action(SettingAction::SetViewMode(ViewMode::Tiles));
        assert_eq!(st.config.features.view_mode, ViewMode::Tiles);
        assert!(!st.view_menu_open);
        let tiles_m = st.view_metrics(0.0, 900.0);
        assert!(tiles_m.cols >= 2);
        assert!(tiles_m.cell_h >= 58.0);

        st.apply_setting_action(SettingAction::SetViewMode(ViewMode::Content));
        assert_eq!(st.config.features.view_mode, ViewMode::Content);
        let content_m = st.view_metrics(0.0, 900.0);
        assert_eq!(content_m.cols, 1);
        assert!(content_m.cell_h >= 56.0);
    }

    #[test]
    fn finder_text_selection_ctrl_a_and_shift_motion() {
        let mut st = ExplorerState::new(
            PathBuf::from(wynx_core::HOME_SENTINEL),
            Vec::new(),
            AppConfig::default(),
            true,
        );
        st.search_insert_str("hello world");
        assert_eq!(st.search_text, "hello world");
        assert_eq!(st.search_cursor, 11);
        assert_eq!(st.search_selection_range(), None);

        st.search_select_all();
        assert_eq!(st.search_selection_range(), Some((0, 11)));
        assert_eq!(st.search_selected_text(), Some("hello world"));

        // Shift+Left shrinks selection from the end toward cursor.
        st.search_step_char(-1, true);
        assert_eq!(st.search_cursor, 10);
        assert_eq!(st.search_selection_range(), Some((0, 10)));

        // Typing replaces only the selected range.
        st.search_insert_str("X");
        assert_eq!(st.search_text, "Xd");
        assert_eq!(st.search_cursor, 1);
        assert_eq!(st.search_selection_range(), None);

        // Shift+End selects from cursor to end and Backspace removes it cleanly.
        st.search_move_cursor(st.search_text.len(), true);
        assert_eq!(st.search_selected_text(), Some("d"));
        st.search_backspace(false);
        assert_eq!(st.search_text, "X");
        assert_eq!(st.search_cursor, 1);
    }
}
