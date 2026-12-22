#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod search_bridge;
mod shell_dnd;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use parking_lot::RwLock;
use tracing::{error, info, warn};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HINSTANCE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::DROPEFFECT_MOVE;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHELLEXECUTEINFOW, SHOpenWithDialog,
    SetCurrentProcessExplicitAppUserModelID, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GCLP_HICON, GCLP_HICONSM, GetCursorPos, GetSystemMetrics, GetWindowRect, ICON_BIG, ICON_SMALL,
    IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SW_SHOWNORMAL, SendMessageW, SetClassLongPtrW, WM_SETICON,
};
use windows::core::{PCWSTR, PROPVARIANT, w};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Icon, Window, WindowId};
use wynx_core::{
    AppConfig, BackdropMode, BackgroundStyle, ColorPalettePreset, HOME_SENTINEL, OPTIONS_SENTINEL,
    RECYCLE_BIN_SENTINEL, WYNXEXP_AUTHOR, WYNXEXP_PROVENANCE, WYNXEXP_REPOSITORY,
    extract_best_accents_from_rgba, is_home_path, is_options_path, is_recycle_bin_path,
};

#[used]
static WYNXEXP_AUTHORSHIP_MARKER: &str = WYNXEXP_PROVENANCE;
use wynx_fs::direct_io::unique_dest_path;
use wynx_fs::{
    ArchiveFormat, DirEntryItem, FsEngine, ListSort, OpKind, ThumbnailBitmap, decode_image_rgba,
    default_archive_name, is_archive_path, pick_background_image_dialog, pick_folder_dialog,
    restore_recycled_item,
};
use wynx_gfx::{
    CaptionHitState, DwmBackdrop, GfxRenderer, configure_dwm_backdrop, extract_hwnd,
    install_borderless_hittest, is_windows_dark_mode, set_device_change_callback,
};
use wynx_indexer::ntfs::discover_volumes;
use wynx_ui::{
    CompressModalState, ContextMenuAction, ContextMenuState, DragState, DropAction, ExplorerRow,
    ExplorerState, HitAction, ResizePanel, SettingAction, SidebarLocation, UiLayoutRects,
    ViewFilter, build_frame,
};

use crate::search_bridge::{SearchBridge, SearchReply};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccentApplyMode {
    Never,
    IfAutoEnabled,
    Always,
}

#[derive(Debug)]
enum AppEvent {
    Wake,
    DirLoaded {
        dir: PathBuf,
        result: std::result::Result<Vec<DirEntryItem>, String>,
    },
    SearchCompleted(SearchReply),
    BgImageLoaded {
        path: PathBuf,
        accent_mode: AccentApplyMode,
        result: std::result::Result<ThumbnailBitmap, String>,
    },
    ExpandFolderPicked {
        archive: PathBuf,
        dest_dir: PathBuf,
    },
    VolumesDiscovered(Vec<SidebarLocation>),
    DriveIndexed {
        root: String,
        entries: usize,
    },
}

struct PendingDrag {
    start_pos: (f32, f32),
    sources: Vec<PathBuf>,
    label: String,
    defer_single_select: Option<usize>,
}

struct WynxApp {
    rt: Option<tokio::runtime::Runtime>,
    proxy: EventLoopProxy<AppEvent>,
    fs: Arc<FsEngine>,
    search: Arc<SearchBridge>,

    window: Option<Arc<Window>>,
    gfx: Option<GfxRenderer>,
    caption_hits: Option<Arc<RwLock<CaptionHitState>>>,
    state: ExplorerState,
    last_layout: Option<UiLayoutRects>,
    modifiers: ModifiersState,
    last_click: Option<(Instant, usize)>,
    last_terminal_ops: usize,
    last_anim_step: Instant,
    needs_anim_redraw: bool,
    next_anim_frame: Instant,
    pending_drag: Option<PendingDrag>,
    external_hover_paths: Vec<PathBuf>,
    pending_external_drops: Vec<PathBuf>,
    pending_external_drop_target: Option<DropAction>,
    known_drive_roots: HashSet<String>,
    volumes_initialized: bool,
    vol_watch_signal: Arc<(Mutex<u64>, Condvar)>,
    stop_vol_watch: Arc<AtomicBool>,
    should_exit: bool,
}

impl WynxApp {
    fn new(proxy: EventLoopProxy<AppEvent>) -> Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        let fs = Arc::new(FsEngine::new(rt.handle().clone()));
        let proxy_wake = proxy.clone();
        fs.set_wake_callback(Arc::new(move || {
            let _ = proxy_wake.send_event(AppEvent::Wake);
        }));

        let search = Arc::new(SearchBridge::new(rt.handle().clone()));

        let sidebar = build_sidebar_locations_fast();
        let vol_watch_signal = Arc::new((Mutex::new(0u64), Condvar::new()));
        let stop_vol_watch = Arc::new(AtomicBool::new(false));
        spawn_volume_monitor(
            proxy.clone(),
            Arc::clone(&vol_watch_signal),
            Arc::clone(&stop_vol_watch),
        );
        let mut config = AppConfig::load_or_default();
        let mut seeded_pins = false;
        if !config.home.pinned_initialized {
            if let Ok(home_dir) = std::env::var("USERPROFILE") {
                let hp = PathBuf::from(home_dir);
                for name in ["Desktop", "Downloads", "Documents"] {
                    let p = hp.join(name);
                    if p.exists() && !config.home.is_pinned(&p) {
                        config.home.pinned.push(p);
                    }
                }
            }
            config.home.pinned_initialized = true;
            seeded_pins = true;
        }
        // Always open to Home as the default landing section.
        let initial_dir = PathBuf::from(HOME_SENTINEL);
        let system_is_dark = is_windows_dark_mode();
        let mut state = ExplorerState::new(initial_dir, sidebar, config, system_is_dark);
        state.config_dirty = seeded_pins;

        Ok(Self {
            rt: Some(rt),
            proxy,
            fs,
            search,
            window: None,
            gfx: None,
            caption_hits: None,
            state,
            last_layout: None,
            modifiers: ModifiersState::empty(),
            last_click: None,
            last_terminal_ops: 0,
            last_anim_step: Instant::now(),
            needs_anim_redraw: false,
            next_anim_frame: Instant::now(),
            pending_drag: None,
            external_hover_paths: Vec::new(),
            pending_external_drops: Vec::new(),
            pending_external_drop_target: None,
            known_drive_roots: HashSet::new(),
            volumes_initialized: false,
            vol_watch_signal,
            stop_vol_watch,
            should_exit: false,
        })
    }

    fn open_in_new_tab(&mut self, dir: PathBuf) {
        if !dir.is_dir() && !is_home_path(&dir) && !is_recycle_bin_path(&dir) && !is_options_path(&dir)
        {
            return;
        }
        self.state.add_tab(dir);
        self.refresh_current_dir();
    }

    fn open_options_tab(&mut self) {
        self.state.palette_open = false;
        self.state.settings_open = false;
        let opts = PathBuf::from(OPTIONS_SENTINEL);
        if let Some(idx) = self.state.tabs.iter().position(|t| t.current_dir == opts) {
            if self.state.active_tab == idx {
                if self.state.tabs.len() > 1 {
                    self.close_tab(idx);
                } else {
                    self.navigate_to(PathBuf::from(HOME_SENTINEL), true);
                }
            } else {
                self.switch_tab(idx);
            }
        } else {
            self.open_in_new_tab(opts);
        }
    }

    fn switch_tab(&mut self, idx: usize) {
        if self.state.switch_to_tab(idx)
            && (self.state.is_loading_dir
                || (!self.state.search_active
                    && self.state.entries.is_empty()
                    && !self.state.is_home()
                    && !self.state.is_options()))
        {
            self.refresh_current_dir();
        }
    }

    fn close_tab(&mut self, idx: usize) {
        if self.state.close_tab(idx)
            && self.state.is_loading_dir
            && !self.state.is_home()
            && !self.state.is_options()
            && !self.state.search_active
        {
            self.refresh_current_dir();
        }
    }

    fn format_zoom_status(sz: f32) -> String {
        let pct = ((sz / 20.0) * 100.0).round() as u32;
        format!("Zoom: {pct}% ({} px)", sz.round() as u32)
    }

    fn copy_selected_to_clipboard(&mut self, is_cut: bool) {
        let paths = self.state.selected_paths();
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        let verb = if is_cut { "Cut" } else { "Copied" };
        match shell_dnd::copy_files_to_os_clipboard(&paths, is_cut) {
            Ok(()) => {
                self.state.status_message = format!("{verb} {count} item(s) (ready for OS paste)");
            }
            Err(err) => {
                warn!(error = %err, "Failed to mirror selection to Windows clipboard");
                self.state.status_message = format!("{verb} {count} item(s)");
            }
        }
        self.state.clipboard = Some((paths, is_cut));
    }

    fn paste_from_clipboard(&mut self) {
        if self.state.is_home() || self.state.is_recycle_bin() || self.state.is_options() {
            self.state.status_message = "Open a folder to paste items".to_string();
            return;
        }
        let clip = shell_dnd::read_files_from_os_clipboard()
            .filter(|(p, _)| !p.is_empty())
            .or_else(|| self.state.clipboard.clone());
        let Some((paths, is_cut)) = clip else {
            return;
        };
        let valid: Vec<PathBuf> = paths.into_iter().filter(|p| p.exists()).collect();
        if valid.is_empty() {
            return;
        }
        let dest = self.state.current_dir.clone();
        let count = valid.len();
        let kind = if is_cut {
            OpKind::Move {
                sources: valid,
                dest_dir: dest,
                use_shell_ui: false,
            }
        } else {
            OpKind::Copy {
                sources: valid,
                dest_dir: dest,
                use_shell_ui: false,
            }
        };
        self.fs.submit(kind);
        if is_cut {
            self.state.clipboard = None;
            unsafe {
                if OpenClipboard(HWND::default()).is_ok() {
                    let _ = EmptyClipboard();
                    let _ = CloseClipboard();
                }
            }
        }
        self.state.status_message =
            format!("{} {count} item(s)", if is_cut { "Moving" } else { "Pasting" });
        self.refresh_after_short_delay();
    }

    fn maybe_start_external_drag(&mut self) -> bool {
        let Some(drag) = self.state.drag_state.as_ref() else {
            return false;
        };
        if drag.is_external || drag.sources.is_empty() {
            return false;
        }
        let sources = drag.sources.clone();
        self.state.drag_state = None;
        self.pending_drag = None;
        if let Some(win) = &self.window {
            win.set_cursor(CursorIcon::Default);
        }
        let effect = shell_dnd::start_external_file_drag(&sources);
        if (effect & DROPEFFECT_MOVE.0) != 0 {
            self.state.selected.clear();
            self.state.focused_idx = None;
            self.state.status_message = format!("Moved {} item(s) externally", sources.len());
            self.refresh_after_short_delay();
        } else if effect != 0 {
            self.state.status_message = format!("Shared {} item(s) externally", sources.len());
        } else {
            self.state.status_message = "External drag cancelled".to_string();
        }
        true
    }

    fn format_drag_label(sources: &[PathBuf]) -> String {
        if sources.len() == 1 {
            sources[0]
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| sources[0].display().to_string())
        } else {
            format!("{} items", sources.len())
        }
    }

    fn update_drag_copy_flag(&mut self) {
        if let Some(drag) = &self.state.drag_state {
            self.state.force_copy_drag = if drag.is_external {
                !self.modifiers.shift_key()
            } else {
                self.modifiers.control_key()
            };
        }
    }

    fn execute_drop(&mut self, sources: Vec<PathBuf>, is_external: bool, action: DropAction) {
        if sources.is_empty() {
            return;
        }
        let resolved = match action {
            DropAction::IntoTab(idx) => {
                let Some(dir) = self.state.tab_dir(idx).map(Path::to_path_buf) else {
                    return;
                };
                if is_home_path(&dir) {
                    DropAction::PinToQuickAccess
                } else if is_options_path(&dir) {
                    return;
                } else if is_recycle_bin_path(&dir) {
                    DropAction::IntoTrash
                } else {
                    DropAction::IntoDir(dir)
                }
            }
            other => other,
        };

        match resolved {
            DropAction::IntoTrash => {
                self.submit_delete(sources, false);
            }
            DropAction::PinToQuickAccess => {
                let mut added = 0usize;
                for p in &sources {
                    if self.state.config.home.ensure_pinned(p) {
                        added += 1;
                    }
                }
                if added > 0 {
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                    self.state.status_message = format!("Pinned {added} item(s) to Quick Access");
                } else {
                    self.state.status_message = "Already pinned in Quick Access".to_string();
                }
            }
            DropAction::IntoDir(dest_dir) => {
                if !dest_dir.is_dir() {
                    return;
                }
                let is_copy = if is_external {
                    !self.modifiers.shift_key()
                } else {
                    self.modifiers.control_key()
                };
                let valid_sources: Vec<PathBuf> = sources
                    .into_iter()
                    .filter(|src| {
                        if *src == dest_dir || dest_dir.starts_with(src) {
                            return false;
                        }
                        if !is_copy && src.parent() == Some(dest_dir.as_path()) {
                            return false;
                        }
                        true
                    })
                    .collect();
                if valid_sources.is_empty() {
                    return;
                }
                let count = valid_sources.len();
                let dest_name = dest_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| dest_dir.display().to_string());
                let kind = if is_copy {
                    OpKind::Copy {
                        sources: valid_sources,
                        dest_dir,
                        use_shell_ui: false,
                    }
                } else {
                    OpKind::Move {
                        sources: valid_sources,
                        dest_dir,
                        use_shell_ui: false,
                    }
                };
                self.fs.submit(kind);
                if !is_copy {
                    self.state.selected.clear();
                    self.state.focused_idx = None;
                }
                self.state.status_message = format!(
                    "{} {count} item(s) to {dest_name}",
                    if is_copy { "Copying" } else { "Moving" }
                );
                self.refresh_after_short_delay();
            }
            DropAction::IntoTab(_) => {}
        }
    }

    fn navigate_to(&mut self, dir: PathBuf, record_history: bool) {
        if !dir.is_dir() && !is_home_path(&dir) && !is_recycle_bin_path(&dir) && !is_options_path(&dir)
        {
            return;
        }
        self.state.search_active = false;
        self.state.search_focused = false;
        self.state.rename_active = None;
        self.state.path_edit = None;
        self.state.current_dir = dir.clone();
        self.state.scroll_y = 0.0;
        self.state.target_scroll_y = 0.0;
        self.state.selected.clear();
        self.state.focused_idx = None;
        self.state.selection_anchor = None;
        self.state.is_loading_dir = !is_home_path(&dir) && !is_options_path(&dir);
        self.state.status_message = if is_home_path(&dir) {
            "Home".to_string()
        } else if is_options_path(&dir) {
            "Options & Appearance".to_string()
        } else if is_recycle_bin_path(&dir) {
            "Loading Recycle Bin...".to_string()
        } else {
            format!("Loading {}", dir.display())
        };

        if record_history {
            self.state.history.truncate(self.state.history_idx + 1);
            if self.state.history.last() != Some(&dir) {
                self.state.history.push(dir.clone());
                self.state.history_idx = self.state.history.len() - 1;
            }
        }

        self.refresh_current_dir();
    }

    fn refresh_current_dir(&mut self) {
        if is_home_path(&self.state.current_dir) || is_options_path(&self.state.current_dir) {
            self.state.entries.clear();
            self.state.is_loading_dir = false;
            return;
        }
        let dir = self.state.current_dir.clone();
        let sort = self.state.sort;
        let proxy = self.proxy.clone();
        self.state.is_loading_dir = true;

        self.fs.list_dir_async(dir.clone(), sort, move |res| {
            let mapped = res.map_err(|e| e.to_string());
            let _ = proxy.send_event(AppEvent::DirLoaded { dir, result: mapped });
        });
    }

    fn trigger_search(&mut self) {
        let q = self.state.search_text.trim().to_string();
        if q.is_empty() {
            self.state.search_active = false;
            self.state.search_loading = false;
            self.state.search_results_query.clear();
            self.refresh_current_dir();
            return;
        }
        let was_searching = self.state.search_active;
        self.state.search_active = true;
        self.state.search_loading = true;
        self.state.search_results_query = q.clone();
        self.state.search_elapsed_ms = 0.0;
        if !was_searching {
            self.state.entries.clear();
        }
        self.state.scroll_y = 0.0;
        self.state.target_scroll_y = 0.0;
        self.state.selected.clear();
        self.state.selection_anchor = None;
        self.state.status_message = format!("Searching \"{q}\"...");

        let scope_dir = if !self.state.is_home()
            && !self.state.is_recycle_bin()
            && !self.state.is_options()
            && self.state.current_dir.exists()
        {
            Some(self.state.current_dir.clone())
        } else {
            None
        };

        let proxy = self.proxy.clone();
        self.search.query_async(q, scope_dir, 500, move |reply| {
            let _ = proxy.send_event(AppEvent::SearchCompleted(reply));
        });
    }

    fn open_file_and_record(&mut self, path: &Path) {
        if path.is_dir() {
            self.navigate_to(path.to_path_buf(), true);
            return;
        }
        match open_with_default(path) {
            Ok(()) => {
                // Record only real files (never folders) visited inside WynxExp.
                if path.is_file() && !is_recycle_bin_path(&self.state.current_dir) {
                    let now_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);
                    self.state.config.home.record_recent_file(path, now_ms);
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                }
            }
            Err(err) => {
                self.state.status_message = format!("Failed to open: {err}");
            }
        }
    }

    fn activate_row(&mut self, idx: usize) {
        let Some(entry) = self.state.entries.get(idx).cloned() else {
            return;
        };
        if entry.flags.is_dir() {
            self.navigate_to(entry.full_path, true);
        } else {
            self.open_file_and_record(&entry.full_path);
        }
    }

    fn handle_hit_action(&mut self, action: HitAction) {
        match action {
            HitAction::NavBack => {
                if self.state.history_idx > 0 {
                    self.state.history_idx -= 1;
                    let target = self.state.history[self.state.history_idx].clone();
                    self.navigate_to(target, false);
                }
            }
            HitAction::NavForward => {
                if self.state.history_idx + 1 < self.state.history.len() {
                    self.state.history_idx += 1;
                    let target = self.state.history[self.state.history_idx].clone();
                    self.navigate_to(target, false);
                }
            }
            HitAction::NavUp => {
                if !self.state.is_home() && !self.state.is_recycle_bin() && !self.state.is_options()
                {
                    if let Some(parent) = self.state.current_dir.parent() {
                        self.navigate_to(parent.to_path_buf(), true);
                    }
                }
            }
            HitAction::RefreshDir => {
                if self.state.search_active {
                    self.trigger_search();
                } else {
                    self.refresh_current_dir();
                    self.state.status_message = "Refreshed".to_string();
                }
            }
            HitAction::NavigatePath(path) => {
                self.state.finder_open = false;
                self.state.search_focused = false;
                self.navigate_to(path, true);
            }
            HitAction::OpenPath(path) | HitAction::OpenRecentFile(path) => {
                if !path.exists() {
                    self.state.status_message = format!("Missing item: {}", path.display());
                    return;
                }
                self.state.finder_open = false;
                self.state.search_focused = false;
                self.open_file_and_record(&path);
            }
            HitAction::UnpinPath(path) => {
                if self.state.config.home.is_pinned(&path) {
                    self.state.config.home.toggle_pin(&path);
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                }
            }
            HitAction::SwitchTab(idx) => {
                self.switch_tab(idx);
            }
            HitAction::CloseTab(idx) => {
                self.close_tab(idx);
            }
            HitAction::NewTab => {
                self.open_in_new_tab(PathBuf::from(HOME_SENTINEL));
            }
            HitAction::ClearRecentFiles => {
                self.state.config.home.recent_files.clear();
                self.state.config_dirty = true;
                self.flush_dwm_and_config(true);
                self.state.status_message = "Cleared recent files".to_string();
            }
            HitAction::FocusPathEdit => {
                if self.state.path_edit.is_none() {
                    let initial = if self.state.is_home() {
                        "Home".to_string()
                    } else if self.state.is_options() {
                        "Options".to_string()
                    } else if self.state.is_recycle_bin() {
                        "Recycle Bin".to_string()
                    } else {
                        self.state.current_dir.display().to_string()
                    };
                    self.state.path_edit = Some(initial);
                }
                self.state.search_focused = false;
                self.state.rename_active = None;
            }
            HitAction::FocusSearch => {
                self.state.finder_open = true;
                self.state.search_focused = true;
                self.state.search_cursor = self.state.search_text.len();
                self.state.search_sel_anchor = None;
                self.state.view_menu_open = false;
                self.state.palette_open = false;
                self.state.context_menu = None;
                self.state.path_edit = None;
                self.state.rename_active = None;
            }
            HitAction::CloseFinder => {
                self.state.finder_open = false;
                self.state.search_focused = false;
                self.state.search_sel_anchor = None;
            }
            HitAction::InsertSearchPrefix(prefix) => {
                self.state.finder_open = true;
                self.state.search_focused = true;
                if !self.state.search_text.is_empty() && !self.state.search_text.ends_with(' ') {
                    self.state.search_insert_str(" ");
                }
                self.state.search_insert_str(&prefix);
                self.trigger_search();
            }
            HitAction::ClearSearch => {
                self.state.clear_search_input();
                self.state.search_active = false;
                self.state.search_focused = self.state.finder_open;
                self.refresh_current_dir();
            }
            HitAction::NewFolder => {
                if self.state.is_home() || self.state.is_recycle_bin() || self.state.is_options() {
                    self.state.status_message = "Open a folder first to create items".to_string();
                    return;
                }
                let target =
                    unique_dest_path(&self.state.current_dir, std::ffi::OsStr::new("New folder"));
                self.fs.submit(OpKind::CreateDir { path: target });
                self.refresh_after_short_delay();
            }
            HitAction::Undo => {
                if self.fs.undo().is_some() {
                    self.refresh_after_short_delay();
                }
            }
            HitAction::Redo => {
                if self.fs.redo().is_some() {
                    self.refresh_after_short_delay();
                }
            }
            HitAction::SortBy(sort) => {
                self.state.sort = sort;
                if !self.state.search_active {
                    self.refresh_current_dir();
                }
            }
            HitAction::CycleSort => {
                self.state.sort = match self.state.sort {
                    ListSort::NameAsc => ListSort::NameDesc,
                    ListSort::NameDesc => ListSort::SizeDesc,
                    ListSort::SizeDesc => ListSort::ModifiedDesc,
                    ListSort::ModifiedDesc => ListSort::TypeAsc,
                    ListSort::TypeAsc => ListSort::NameAsc,
                };
                if !self.state.search_active {
                    self.refresh_current_dir();
                }
            }
            HitAction::CycleFilter => {
                self.state.filter = self.state.filter.next();
                self.state.selected.clear();
                self.state.focused_idx = None;
                if self.state.search_active {
                    self.trigger_search();
                } else {
                    self.refresh_current_dir();
                }
            }
            HitAction::ConfirmDeletePermanent => {
                if let Some(paths) = self.state.confirm_delete_paths.take() {
                    if !paths.is_empty() {
                        self.fs.submit(OpKind::DeletePermanent { paths });
                        self.refresh_after_short_delay();
                    }
                }
            }
            HitAction::CancelDeleteConfirm => {
                self.state.confirm_delete_paths = None;
            }
            HitAction::SetCompressFormat(fmt) => {
                if let Some(modal) = &mut self.state.compress_modal {
                    modal.format = fmt;
                }
            }
            HitAction::ConfirmCompress => {
                if let Some(modal) = self.state.compress_modal.take() {
                    let sanitized: String = modal
                        .name
                        .trim()
                        .chars()
                        .filter(|c| {
                            !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                        })
                        .collect();
                    let stem = if sanitized.is_empty() {
                        "Archive".to_string()
                    } else {
                        sanitized
                    };
                    let dest_parent = if self.state.is_home() || self.state.is_recycle_bin() {
                        modal
                            .sources
                            .first()
                            .and_then(|p| p.parent().map(PathBuf::from))
                            .unwrap_or_else(|| self.state.current_dir.clone())
                    } else {
                        self.state.current_dir.clone()
                    };
                    let filename = format!("{stem}.{}", modal.format.extension());
                    let dest_archive =
                        unique_dest_path(&dest_parent, std::ffi::OsStr::new(&filename));
                    self.fs.submit(OpKind::Compress {
                        sources: modal.sources,
                        dest_archive,
                    });
                    self.refresh_after_short_delay();
                }
            }
            HitAction::CancelCompress => {
                self.state.compress_modal = None;
            }
            HitAction::SidebarItem(idx) => {
                if let Some(loc) = self.state.sidebar.get(idx) {
                    self.navigate_to(loc.path.clone(), true);
                }
            }
            HitAction::FileRow(idx) => {
                self.state.search_focused = false;
                let now = Instant::now();
                let is_double = self.last_click.is_some_and(|(t, prev)| {
                    prev == idx && now.duration_since(t) < Duration::from_millis(400)
                });
                self.last_click = Some((now, idx));

                if self.modifiers.shift_key() {
                    let anchor = self
                        .state
                        .selection_anchor
                        .or(self.state.focused_idx)
                        .unwrap_or(idx);
                    if !self.modifiers.control_key() {
                        self.state.selected.clear();
                    }
                    let lo = anchor.min(idx);
                    let hi = anchor.max(idx);
                    for i in lo..=hi {
                        self.state.selected.insert(i);
                    }
                    self.state.selection_anchor = Some(anchor);
                } else if self.modifiers.control_key() {
                    if !self.state.selected.remove(&idx) {
                        self.state.selected.insert(idx);
                    }
                    self.state.selection_anchor = Some(idx);
                } else {
                    self.state.selected.clear();
                    self.state.selected.insert(idx);
                    self.state.selection_anchor = Some(idx);
                }
                self.state.focused_idx = Some(idx);

                if is_double {
                    self.activate_row(idx);
                }
            }
            HitAction::CancelOp(id) => self.fs.cancel(id),
            HitAction::TogglePauseOp(id) => self.fs.toggle_pause(id),
            HitAction::ToggleInspector => {
                self.state.show_inspector = !self.state.show_inspector;
                self.state.config.features.show_inspector = self.state.show_inspector;
                self.state.config_dirty = true;
                self.flush_dwm_and_config(true);
            }
            HitAction::ToggleSettings => {
                self.open_options_tab();
            }
            HitAction::ToggleViewMenu => {
                self.state.view_menu_open = !self.state.view_menu_open;
                if self.state.view_menu_open {
                    self.state.finder_open = false;
                    self.state.search_focused = false;
                    self.state.palette_open = false;
                    self.state.context_menu = None;
                }
            }
            HitAction::TogglePalette => {
                self.state.palette_open = !self.state.palette_open;
            }
            HitAction::Setting(act) => {
                match act {
                    SettingAction::BrowseBackgroundImage => {
                        let owner_hwnd = self
                            .window
                            .as_ref()
                            .and_then(|w| extract_hwnd(w))
                            .map(|h| h.0 as isize);
                        let proxy = self.proxy.clone();
                        std::thread::spawn(move || {
                            if let Some(path) = pick_background_image_dialog(owner_hwnd) {
                                let res =
                                    decode_image_rgba(&path, 2560).map_err(|e| e.to_string());
                                let _ = proxy.send_event(AppEvent::BgImageLoaded {
                                    path,
                                    accent_mode: AccentApplyMode::IfAutoEnabled,
                                    result: res,
                                });
                            }
                        });
                        return;
                    }
                    SettingAction::MatchAccentFromBackground => {
                        if let Some(bg_path) = self.state.config.appearance.background_image.clone() {
                            self.load_background_image_async(bg_path, AccentApplyMode::Always);
                        }
                        return;
                    }
                    SettingAction::ClearBackgroundImage => {
                        if let Some(gfx) = &mut self.gfx {
                            gfx.clear_background_image();
                        }
                    }
                    _ => {}
                }
                self.state.apply_setting_action(act);
                if matches!(act, SettingAction::ToggleShowHidden | SettingAction::ResetDefaults) {
                    if matches!(act, SettingAction::ResetDefaults) {
                        if let Some(gfx) = &mut self.gfx {
                            gfx.clear_background_image();
                        }
                    }
                    if self.state.search_active {
                        self.trigger_search();
                    } else {
                        self.refresh_current_dir();
                    }
                }
                self.flush_dwm_and_config(true);
            }
            HitAction::SliderStart(kind) => {
                self.state.active_slider = Some(kind);
                let mx = self.state.mouse_pos.0;
                if let Some(track) = self
                    .state
                    .slider_tracks
                    .iter()
                    .find(|t| t.kind == kind)
                    .cloned()
                {
                    self.state.apply_slider_value(kind, track.value_at_x(mx));
                }
            }
            HitAction::StartResize(panel) => {
                self.state.active_resize = Some(panel);
            }
            HitAction::ContextAction(act) => {
                let ctx = self.state.context_menu.take();
                self.handle_context_action(act, ctx);
            }
            HitAction::WinMinimize => {
                if let Some(w) = &self.window {
                    w.set_minimized(true);
                }
            }
            HitAction::WinMaximize => {
                if let Some(w) = &self.window {
                    w.set_maximized(!w.is_maximized());
                }
            }
            HitAction::WinClose => {
                self.state.active_slider = None;
                self.state.active_resize = None;
                self.flush_dwm_and_config(true);
                self.should_exit = true;
            }
            HitAction::Noop => {}
        }
    }

    fn handle_context_action(&mut self, act: ContextMenuAction, ctx: Option<ContextMenuState>) {
        let ctx_target = ctx.as_ref().and_then(|c| c.target_path.clone());
        match act {
            ContextMenuAction::Open => {
                if let Some(p) = ctx_target {
                    self.open_file_and_record(&p);
                } else if let Some(idx) = self.state.focused_idx {
                    self.activate_row(idx);
                }
            }
            ContextMenuAction::OpenWith => {
                let target = ctx_target.or_else(|| self.state.selected_paths().into_iter().next());
                if let Some(p) = target {
                    if p.is_file() {
                        let name = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        self.state.status_message = format!("Choose app for \"{name}\"...");
                        std::thread::Builder::new()
                            .name("wynx-open-with".into())
                            .spawn(move || {
                                if let Err(err) = open_with_app_picker(&p) {
                                    warn!(error = %err, "Open with dialog failed");
                                }
                            })
                            .ok();
                    }
                }
            }
            ContextMenuAction::OpenInNewTab => {
                let target = ctx_target.or_else(|| self.state.selected_paths().into_iter().next());
                if let Some(p) = target {
                    self.open_in_new_tab(p);
                }
            }
            ContextMenuAction::OpenContainingFolder => {
                if let Some(p) = ctx_target {
                    if let Some(parent) = p.parent() {
                        self.navigate_to(parent.to_path_buf(), true);
                    }
                }
            }
            ContextMenuAction::TogglePin => {
                let target = ctx_target.or_else(|| self.state.selected_paths().into_iter().next());
                if let Some(p) = target {
                    let pinned = self.state.config.home.toggle_pin(&p);
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("item");
                    self.state.status_message = if pinned {
                        format!("Pinned \"{name}\" to Quick Access")
                    } else {
                        format!("Unpinned \"{name}\" from Quick Access")
                    };
                }
            }
            ContextMenuAction::TogglePinCurrentDir => {
                let p = self.state.current_dir.clone();
                if !is_home_path(&p) && !is_recycle_bin_path(&p) {
                    let pinned = self.state.config.home.toggle_pin(&p);
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                    self.state.status_message = if pinned {
                        format!("Pinned {} to Quick Access", p.display())
                    } else {
                        format!("Unpinned {} from Quick Access", p.display())
                    };
                }
            }
            ContextMenuAction::RemoveRecent => {
                if let Some(p) = ctx_target {
                    self.state.config.home.remove_recent_file(&p);
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                    self.state.status_message = "Removed from Recent Files".to_string();
                }
            }
            ContextMenuAction::RestoreFromTrash => {
                let paths = self.state.selected_paths();
                if !paths.is_empty() {
                    let mut restored = 0usize;
                    let mut last_err = None;
                    for p in paths {
                        match restore_recycled_item(&p) {
                            Ok(_) => restored += 1,
                            Err(err) => last_err = Some(err.to_string()),
                        }
                    }
                    self.state.status_message = if let Some(err) = last_err {
                        format!("Restored {restored} item(s); error: {err}")
                    } else {
                        format!("Restored {restored} item(s)")
                    };
                    self.refresh_current_dir();
                }
            }
            ContextMenuAction::Copy => {
                self.copy_selected_to_clipboard(false);
            }
            ContextMenuAction::Cut => {
                self.copy_selected_to_clipboard(true);
            }
            ContextMenuAction::Paste => {
                self.paste_from_clipboard();
            }
            ContextMenuAction::Rename => {
                if let Some(idx) = self.state.focused_idx {
                    if let Some(row) = self.state.entries.get(idx) {
                        self.state.rename_active = Some((idx, row.name.clone()));
                    }
                }
            }
            ContextMenuAction::Trash => {
                let paths = self.state.selected_paths();
                if !paths.is_empty() {
                    self.submit_delete(paths, false);
                }
            }
            ContextMenuAction::DeletePermanent => {
                let paths = self.state.selected_paths();
                if !paths.is_empty() {
                    self.submit_delete(paths, true);
                }
            }
            ContextMenuAction::CopyPath => {
                let selected = if let Some(p) = ctx_target {
                    vec![p]
                } else {
                    self.state.selected_paths()
                };
                let target_paths = if selected.is_empty() {
                    vec![self.state.current_dir.clone()]
                } else {
                    selected
                };
                let joined = target_paths
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\r\n");
                match copy_text_to_clipboard(&joined) {
                    Ok(()) => {
                        self.state.status_message = if target_paths.len() == 1 {
                            format!("Copied path: {}", joined)
                        } else {
                            format!("Copied {} paths", target_paths.len())
                        };
                    }
                    Err(err) => {
                        self.state.status_message = format!("Clipboard error: {err}");
                    }
                }
            }
            ContextMenuAction::Share => {
                let target = ctx_target
                    .or_else(|| self.state.selected_paths().into_iter().next())
                    .unwrap_or_else(|| self.state.current_dir.clone());
                let text = target.display().to_string();
                let _ = copy_text_to_clipboard(&text);
                if let Err(err) = std::process::Command::new("explorer.exe")
                    .arg(format!("/select,{text}"))
                    .spawn()
                {
                    self.state.status_message = format!("Share launch failed: {err}");
                } else {
                    self.state.status_message = format!("Path copied & revealed: {text}");
                }
            }
            ContextMenuAction::Properties => {
                if let Some(p) = ctx_target.or_else(|| self.state.selected_paths().into_iter().next())
                {
                    self.fs.open_properties(p);
                }
            }
            ContextMenuAction::NewFolder => {
                self.handle_hit_action(HitAction::NewFolder);
            }
            ContextMenuAction::NewFile => {
                let target =
                    unique_dest_path(&self.state.current_dir, std::ffi::OsStr::new("New file.txt"));
                self.fs.submit(OpKind::CreateFile { path: target });
                self.refresh_after_short_delay();
            }
            ContextMenuAction::Refresh => {
                self.refresh_current_dir();
            }
            ContextMenuAction::ToggleShowHidden => {
                self.handle_hit_action(HitAction::Setting(SettingAction::ToggleShowHidden));
            }
            ContextMenuAction::OpenSettings => {
                self.open_options_tab();
            }
            ContextMenuAction::SetAsBackground => {
                if let Some(p) = ctx_target.or_else(|| self.state.selected_paths().into_iter().next())
                {
                    self.load_background_image_async(p, AccentApplyMode::IfAutoEnabled);
                }
            }
            ContextMenuAction::CompressPrompt => {
                if self.state.is_home() || self.state.is_recycle_bin() || self.state.is_options() {
                    self.state.status_message =
                        "Navigate to a folder to compress items".to_string();
                    return;
                }
                let mut sources = self.state.selected_paths();
                if sources.is_empty() {
                    if let Some(p) = ctx_target {
                        sources.push(p);
                    }
                }
                if sources.is_empty() {
                    self.state.status_message =
                        "Select one or more items to compress".to_string();
                    return;
                }
                let name = default_archive_name(&sources);
                self.state.compress_modal = Some(CompressModalState {
                    sources,
                    name,
                    format: ArchiveFormat::Zip,
                });
                self.state.palette_open = false;
            }
            ContextMenuAction::ExpandHere => {
                if let Some(archive) = ctx_target
                    .filter(|p| is_archive_path(p))
                    .or_else(|| self.state.selected_paths().into_iter().find(|p| is_archive_path(p)))
                {
                    let dest_dir = archive
                        .parent()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| self.state.current_dir.clone());
                    self.fs.submit(OpKind::Expand {
                        archive,
                        dest_dir,
                        into_subfolder: false,
                    });
                    self.refresh_after_short_delay();
                }
            }
            ContextMenuAction::ExpandSubfolder => {
                if let Some(archive) = ctx_target
                    .filter(|p| is_archive_path(p))
                    .or_else(|| self.state.selected_paths().into_iter().find(|p| is_archive_path(p)))
                {
                    let dest_dir = archive
                        .parent()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| self.state.current_dir.clone());
                    self.fs.submit(OpKind::Expand {
                        archive,
                        dest_dir,
                        into_subfolder: true,
                    });
                    self.refresh_after_short_delay();
                }
            }
            ContextMenuAction::ExpandPickDest => {
                if let Some(archive) = ctx_target
                    .filter(|p| is_archive_path(p))
                    .or_else(|| self.state.selected_paths().into_iter().find(|p| is_archive_path(p)))
                {
                    let owner_hwnd = self
                        .window
                        .as_ref()
                        .and_then(|w| extract_hwnd(w))
                        .map(|h| h.0 as isize);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        if let Some(dest_dir) =
                            pick_folder_dialog(owner_hwnd, "Extract Archive To")
                        {
                            let _ = proxy.send_event(AppEvent::ExpandFolderPicked {
                                archive,
                                dest_dir,
                            });
                        }
                    });
                }
            }
        }
    }

    fn submit_delete(&mut self, paths: Vec<PathBuf>, force_permanent: bool) {
        let permanent = force_permanent || !self.state.config.features.use_recycle_bin;
        if permanent {
            if self.state.config.features.confirm_permanent_delete {
                self.state.confirm_delete_paths = Some(paths);
            } else {
                self.fs.submit(OpKind::DeletePermanent { paths });
                self.refresh_after_short_delay();
            }
        } else {
            self.fs.submit(OpKind::Trash { paths });
            self.refresh_after_short_delay();
        }
    }

    fn flush_dwm_and_config(&mut self, allow_save: bool) {
        if self.state.dwm_dirty {
            if let Some(win) = &self.window {
                let bd = map_backdrop(self.state.config.appearance.backdrop);
                let dark = self
                    .state
                    .config
                    .appearance
                    .is_dark(self.state.system_is_dark);
                configure_dwm_backdrop(win, bd, dark);
            }
            self.state.dwm_dirty = false;
        }
        if allow_save
            && self.state.config_dirty
            && self.state.active_slider.is_none()
            && self.state.active_resize.is_none()
        {
            match self.state.config.save_default() {
                Ok(()) => {
                    self.state.config_dirty = false;
                }
                Err(err) => {
                    warn!(error = %err, "Failed to persist config.toml");
                    self.state.status_message = format!("Settings save error: {err}");
                }
            }
        }
    }

    fn load_background_image_async(&self, path: PathBuf, accent_mode: AccentApplyMode) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let res = decode_image_rgba(&path, 2560).map_err(|e| e.to_string());
            let _ = proxy.send_event(AppEvent::BgImageLoaded {
                path,
                accent_mode,
                result: res,
            });
        });
    }

    fn begin_clean_shutdown(&mut self, event_loop: &ActiveEventLoop) {
        self.should_exit = true;
        self.needs_anim_redraw = false;
        self.stop_vol_watch.store(true, Ordering::Release);
        {
            let (lock, cvar) = &*self.vol_watch_signal;
            if let Ok(mut seq) = lock.lock() {
                *seq = seq.wrapping_add(1);
                cvar.notify_all();
            }
        }
        self.state.active_slider = None;
        self.state.active_resize = None;
        self.flush_dwm_and_config(true);
        if let Some(w) = &self.window {
            w.set_visible(false);
        }
        // Drop GPU surface/device before destroying HWND so swapchain teardown never stalls.
        self.gfx = None;
        self.window = None;
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
        event_loop.exit();
    }

    fn refresh_after_short_delay(&self) {
        let proxy = self.proxy.clone();
        if let Some(rt) = &self.rt {
            rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(120)).await;
                let _ = proxy.send_event(AppEvent::Wake);
            });
        }
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

impl ApplicationHandler<AppEvent> for WynxApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("WynxExp")
            .with_inner_size(LogicalSize::new(1340.0, 840.0))
            .with_decorations(false)
            .with_visible(false)
            .with_window_icon(make_window_icon());
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create WynxExp window"),
        );

        configure_taskbar_identity(&window);
        let bd = map_backdrop(self.state.config.appearance.backdrop);
        let dark = self
            .state
            .config
            .appearance
            .is_dark(self.state.system_is_dark);
        configure_dwm_backdrop(&window, bd, dark);
        let caption_hits = install_borderless_hittest(&window);
        let sig = Arc::clone(&self.vol_watch_signal);
        set_device_change_callback(
            &window,
            Arc::new(move || {
                let (lock, cvar) = &*sig;
                if let Ok(mut seq) = lock.lock() {
                    *seq = seq.wrapping_add(1);
                    cvar.notify_all();
                }
            }),
        );
        let mut gfx =
            GfxRenderer::new(Arc::clone(&window)).expect("failed to initialize wgpu renderer");

        // Render the initial Liquid Glass frame BEFORE revealing the window so there is
        // never a blank white box or "Not Responding" freeze on launch.
        let inner = window.inner_size();
        if inner.width > 0 && inner.height > 0 {
            if gfx.size() != (inner.width, inner.height) {
                gfx.resize(inner.width, inner.height);
            }
            let (w, h) = gfx.size();
            let (draw_list, layout) =
                build_frame(&mut self.state, &self.fs, &mut gfx, w as f32, h as f32);
            {
                let mut guard = caption_hits.write();
                guard.titlebar_height = layout.toolbar.y + 40.0;
                guard
                    .interactive_rects
                    .clone_from(&self.state.caption_interactive_rects);
            }
            self.last_layout = Some(layout);
            let _ = gfx.render(&draw_list);
        }

        window.set_visible(true);
        window.focus_window();

        self.window = Some(window);
        self.gfx = Some(gfx);
        self.caption_hits = Some(caption_hits);
        if let Some(bg_path) = self.state.config.appearance.background_image.clone() {
            if bg_path.is_file() {
                self.load_background_image_async(bg_path, AccentApplyMode::Never);
            }
        }
        self.refresh_current_dir();
        let search_warm = Arc::clone(&self.search);
        if let Some(rt) = &self.rt {
            rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(800)).await;
                search_warm.ensure_fallback_warm();
            });
        }
        self.needs_anim_redraw = true;
        self.next_anim_frame = Instant::now() + Duration::from_millis(16);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.should_exit {
            return;
        }
        if !self.pending_external_drops.is_empty() {
            let paths = std::mem::take(&mut self.pending_external_drops);
            let target_action = self
                .pending_external_drop_target
                .take()
                .or_else(|| {
                    self.state
                        .drop_target_at(self.state.mouse_pos.0, self.state.mouse_pos.1)
                        .map(|d| d.action.clone())
                })
                .unwrap_or_else(|| {
                    if self.state.is_home() {
                        DropAction::PinToQuickAccess
                    } else if self.state.is_recycle_bin() {
                        DropAction::IntoTrash
                    } else {
                        DropAction::IntoDir(self.state.current_dir.clone())
                    }
                });
            self.state.drag_state = None;
            self.execute_drop(paths, true, target_action);
            self.request_redraw();
        }
        if self.needs_anim_redraw && self.state.window_focused {
            let now = Instant::now();
            if now >= self.next_anim_frame {
                self.request_redraw();
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_anim_frame));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::Wake => {
                let terminal_ops = self
                    .fs
                    .snapshots()
                    .iter()
                    .filter(|s| s.state.is_terminal())
                    .count();
                if terminal_ops != self.last_terminal_ops {
                    self.last_terminal_ops = terminal_ops;
                    if !self.state.search_active {
                        self.refresh_current_dir();
                    }
                }
            }
            AppEvent::DirLoaded { dir, result } => {
                let show_hidden = self.state.config.features.show_hidden;
                if dir == self.state.current_dir && !self.state.search_active {
                    self.state.is_loading_dir = false;
                    match &result {
                        Ok(items) => {
                            let filter = self.state.filter;
                            let rows: Vec<ExplorerRow> = items
                                .iter()
                                .cloned()
                                .map(ExplorerRow::from)
                                .filter(|r| {
                                    matches_view_filter(r, filter)
                                        && (show_hidden || !r.flags.is_hidden())
                                })
                                .collect();
                            let count = rows.len();
                            self.state.entries = rows;
                            self.state.status_message = match filter {
                                ViewFilter::All => format!("Loaded {count} items"),
                                _ => format!("Loaded {count} items ({})", filter.label()),
                            };
                        }
                        Err(err) => {
                            self.state.entries.clear();
                            self.state.status_message = format!("Error: {err}");
                        }
                    }
                    self.state.sync_active_tab_from_state();
                }
                let active_tab = self.state.active_tab;
                for (tab_idx, tab) in self.state.tabs.iter_mut().enumerate() {
                    if tab_idx != active_tab && tab.current_dir == dir && !tab.search_active {
                        tab.is_loading_dir = false;
                        match &result {
                            Ok(items) => {
                                let filter = tab.filter;
                                tab.entries = items
                                    .iter()
                                    .cloned()
                                    .map(ExplorerRow::from)
                                    .filter(|r| {
                                        matches_view_filter(r, filter)
                                            && (show_hidden || !r.flags.is_hidden())
                                    })
                                    .collect();
                                tab.status_message = format!("Loaded {} items", tab.entries.len());
                            }
                            Err(err) => {
                                tab.entries.clear();
                                tab.status_message = format!("Error: {err}");
                            }
                        }
                    }
                }
            }
            AppEvent::SearchCompleted(reply) => {
                let show_hidden = self.state.config.features.show_hidden;
                if self.state.search_active && reply.query_text.trim() == self.state.search_text.trim()
                {
                    self.state.search_loading = false;
                    self.state.search_results_query = reply.query_text.clone();
                    self.state.search_elapsed_ms = reply.elapsed_ms;
                    self.state.service_connected = reply.from_service;
                    let filter = self.state.filter;
                    let rows: Vec<ExplorerRow> = reply
                        .matches
                        .iter()
                        .cloned()
                        .map(ExplorerRow::from)
                        .filter(|r| {
                            matches_view_filter(r, filter) && (show_hidden || !r.flags.is_hidden())
                        })
                        .collect();
                    let count = rows.len();
                    self.state.entries = rows;
                    self.state.status_message =
                        format!("Found {count} hits in {:.2} ms", reply.elapsed_ms);
                    self.state.sync_active_tab_from_state();
                }
                let active_tab = self.state.active_tab;
                for (tab_idx, tab) in self.state.tabs.iter_mut().enumerate() {
                    if tab_idx != active_tab
                        && tab.search_active
                        && reply.query_text.trim() == tab.search_text.trim()
                    {
                        tab.search_loading = false;
                        tab.search_results_query = reply.query_text.clone();
                        tab.search_elapsed_ms = reply.elapsed_ms;
                        let filter = tab.filter;
                        tab.entries = reply
                            .matches
                            .iter()
                            .cloned()
                            .map(ExplorerRow::from)
                            .filter(|r| {
                                matches_view_filter(r, filter)
                                    && (show_hidden || !r.flags.is_hidden())
                            })
                            .collect();
                        tab.status_message = format!(
                            "Found {} hits in {:.2} ms",
                            tab.entries.len(),
                            reply.elapsed_ms
                        );
                    }
                }
            }
            AppEvent::BgImageLoaded {
                path,
                accent_mode,
                result,
            } => match result {
                Ok(bmp) => {
                    if let Some(gfx) = &mut self.gfx {
                        gfx.set_background_image(bmp.width, bmp.height, &bmp.rgba);
                    }
                    self.state.config.appearance.background_image = Some(path.clone());
                    self.state.config.appearance.background_style = BackgroundStyle::CustomImage;
                    let apply_accent = matches!(accent_mode, AccentApplyMode::Always)
                        || (matches!(accent_mode, AccentApplyMode::IfAutoEnabled)
                            && self.state.config.appearance.auto_accent_from_background);
                    let mut matched_accent = false;
                    if apply_accent {
                        let prefer_dark = self
                            .state
                            .config
                            .appearance
                            .is_dark(self.state.system_is_dark);
                        if let Some(pal) = extract_best_accents_from_rgba(&bmp.rgba, prefer_dark) {
                            let app = &mut self.state.config.appearance;
                            app.accent_rgb = pal.primary;
                            app.accent_secondary_rgb = pal.secondary;
                            app.tint_rgb = pal.tint;
                            app.palette = ColorPalettePreset::Custom;
                            matched_accent = true;
                        }
                    }
                    self.state.config_dirty = true;
                    self.flush_dwm_and_config(true);
                    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
                    self.state.status_message = if matched_accent {
                        format!("Background + matched accent: {fname}")
                    } else {
                        format!("Background: {fname}")
                    };
                }
                Err(err) => {
                    self.state.status_message = format!("Background load failed: {err}");
                }
            },
            AppEvent::ExpandFolderPicked { archive, dest_dir } => {
                self.fs.submit(OpKind::Expand {
                    archive,
                    dest_dir,
                    into_subfolder: false,
                });
                self.refresh_after_short_delay();
            }
            AppEvent::VolumesDiscovered(drives) => {
                let next_roots: HashSet<String> = drives
                    .iter()
                    .map(|d| wynx_indexer::arena::normalize_volume_root(&d.path.to_string_lossy()))
                    .collect();
                let added: Vec<String> = next_roots
                    .difference(&self.known_drive_roots)
                    .cloned()
                    .collect();
                let removed: Vec<String> = self
                    .known_drive_roots
                    .difference(&next_roots)
                    .cloned()
                    .collect();

                self.state.sidebar.retain(|loc| !loc.is_drive);
                self.state.sidebar.extend(drives.clone());
                self.known_drive_roots = next_roots;

                if !added.is_empty() || !removed.is_empty() {
                    if self.volumes_initialized {
                        if !self.state.is_home()
                            && !self.state.is_recycle_bin()
                            && !self.state.is_options()
                            && !self.state.current_dir.exists()
                        {
                            self.navigate_to(PathBuf::from(HOME_SENTINEL), true);
                        }
                        if !removed.is_empty() {
                            self.state.status_message =
                                format!("Disconnected {}", removed.join(", "));
                        }
                        if !added.is_empty() {
                            let labels: Vec<String> = drives
                                .iter()
                                .filter(|d| {
                                    added.contains(&wynx_indexer::arena::normalize_volume_root(
                                        &d.path.to_string_lossy(),
                                    ))
                                })
                                .map(|d| d.label.clone())
                                .collect();
                            let shown = if labels.is_empty() {
                                added.join(", ")
                            } else {
                                labels.join(", ")
                            };
                            self.state.status_message = format!("Connected {shown} — scanning...");
                        }
                    }
                    let proxy_idx = self.proxy.clone();
                    self.search.sync_volumes(added, removed, move |root, entries| {
                        let _ = proxy_idx.send_event(AppEvent::DriveIndexed { root, entries });
                    });
                }
                self.volumes_initialized = true;
            }
            AppEvent::DriveIndexed { root, entries } => {
                self.state.status_message =
                    format!("USB / Drive {root} ready ({entries} indexed items)");
            }
        }
        self.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.begin_clean_shutdown(event_loop);
            }
            WindowEvent::ThemeChanged(_) => {
                self.state.system_is_dark = is_windows_dark_mode();
                self.state.dwm_dirty = true;
                self.flush_dwm_and_config(false);
                self.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.state.window_focused = focused;
                if focused {
                    self.last_anim_step = Instant::now();
                    self.request_redraw();
                } else {
                    self.state.active_slider = None;
                    self.state.active_resize = None;
                    self.flush_dwm_and_config(true);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(gfx) = &mut self.gfx {
                    gfx.resize(new_size.width, new_size.height);
                }
                self.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                self.update_drag_copy_flag();
            }
            WindowEvent::HoveredFile(path) => {
                if !self.external_hover_paths.contains(&path) {
                    self.external_hover_paths.push(path);
                }
                let label = Self::format_drag_label(&self.external_hover_paths);
                self.state.drag_state = Some(DragState {
                    sources: self.external_hover_paths.clone(),
                    is_external: true,
                    label,
                });
                self.update_drag_copy_flag();
                self.request_redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.external_hover_paths.clear();
                self.pending_external_drop_target = None;
                if self
                    .state
                    .drag_state
                    .as_ref()
                    .is_some_and(|d| d.is_external)
                {
                    self.state.drag_state = None;
                }
                self.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if self.pending_external_drop_target.is_none() {
                    self.pending_external_drop_target = self
                        .state
                        .drop_target_at(self.state.mouse_pos.0, self.state.mouse_pos.1)
                        .map(|d| d.action.clone());
                }
                self.external_hover_paths.clear();
                if self
                    .state
                    .drag_state
                    .as_ref()
                    .is_some_and(|d| d.is_external)
                {
                    self.state.drag_state = None;
                }
                self.pending_external_drops.push(path);
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let mx = position.x as f32;
                let my = position.y as f32;
                self.state.mouse_pos = (mx, my);
                if let Some(gfx) = &self.gfx {
                    let (w, h) = gfx.size();
                    if w > 0 && h > 0 {
                        let nu = (mx / w as f32).clamp(0.0, 1.0);
                        let nv = (my / h as f32).clamp(0.0, 1.0);
                        let du = nu - self.state.pointer_uv[0];
                        let dv = nv - self.state.pointer_uv[1];
                        let dist = (du * du + dv * dv).sqrt();
                        self.state.pointer_uv = [nu, nv];
                        self.state.pointer_energy =
                            (self.state.pointer_energy + dist * 20.0).clamp(0.0, 1.0);
                    }
                }
                if let Some(kind) = self.state.active_slider {
                    if let Some(track) = self
                        .state
                        .slider_tracks
                        .iter()
                        .find(|t| t.kind == kind)
                        .cloned()
                    {
                        self.state.apply_slider_value(kind, track.value_at_x(mx));
                    }
                }
                if let Some(panel) = self.state.active_resize {
                    match panel {
                        ResizePanel::Sidebar => {
                            self.state.config.features.sidebar_width =
                                (mx - 14.0).clamp(160.0, 420.0);
                            self.state.config_dirty = true;
                        }
                        ResizePanel::Inspector => {
                            if let Some(win) = &self.window {
                                let win_w = win.inner_size().width as f32;
                                self.state.config.features.inspector_width =
                                    ((win_w - 14.0) - mx).clamp(200.0, 480.0);
                                self.state.config_dirty = true;
                            }
                        }
                    }
                }
                if let Some(pending) = &self.pending_drag {
                    if self.state.drag_state.is_none() {
                        let dist = (mx - pending.start_pos.0).hypot(my - pending.start_pos.1);
                        if dist > 6.0 {
                            self.last_click = None;
                            self.state.drag_state = Some(DragState {
                                sources: pending.sources.clone(),
                                is_external: false,
                                label: pending.label.clone(),
                            });
                            self.update_drag_copy_flag();
                        }
                    }
                }
                if self
                    .state
                    .drag_state
                    .as_ref()
                    .is_some_and(|d| !d.is_external)
                {
                    if let Some(win) = &self.window {
                        let size = win.inner_size();
                        let win_w = size.width as f32;
                        let win_h = size.height as f32;
                        if win_w > 8.0
                            && win_h > 8.0
                            && (mx <= 2.0 || my <= 2.0 || mx >= win_w - 2.0 || my >= win_h - 2.0)
                            && self.maybe_start_external_drag()
                        {
                            self.request_redraw();
                            return;
                        }
                    }
                }
                if let Some(win) = &self.window {
                    let over_resize = self.state.active_resize.is_some()
                        || self
                            .state
                            .sidebar_resize_rect
                            .is_some_and(|r| r.contains(mx, my))
                        || self
                            .state
                            .inspector_resize_rect
                            .is_some_and(|r| r.contains(mx, my));
                    win.set_cursor(if self.state.drag_state.is_some() {
                        CursorIcon::Grabbing
                    } else if over_resize {
                        CursorIcon::ColResize
                    } else {
                        CursorIcon::Default
                    });
                }
                self.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                let truly_outside = self.window.as_ref().and_then(|w| extract_hwnd(w)).is_none_or(
                    |hwnd| unsafe {
                        let mut pt = POINT::default();
                        let mut rc = RECT::default();
                        if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rc).is_ok() {
                            const MARGIN: i32 = 4;
                            pt.x <= rc.left + MARGIN
                                || pt.x >= rc.right - MARGIN
                                || pt.y <= rc.top + MARGIN
                                || pt.y >= rc.bottom - MARGIN
                        } else {
                            true
                        }
                    },
                );
                if truly_outside && self.maybe_start_external_drag() {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 72.0,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as f32),
                };
                if self.modifiers.control_key() && dy.abs() > 0.01 {
                    let step = if dy < 0.0 { 4.0 } else { -4.0 };
                    let sz = self.state.adjust_icon_size(step);
                    self.state.status_message = Self::format_zoom_status(sz);
                } else {
                    self.state.target_scroll_y += dy;
                    if let Some(layout) = self.last_layout {
                        self.state.clamp_scroll(layout.list_body.h);
                    }
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let mut need_redraw = false;
                let resolved_drop = self.state.active_drop_target().cloned();
                if let Some(drag) = self.state.drag_state.take() {
                    if !drag.is_external {
                        if let Some(target) = resolved_drop {
                            self.execute_drop(drag.sources, false, target.action);
                        }
                    }
                    self.pending_drag = None;
                    need_redraw = true;
                } else if let Some(pending) = self.pending_drag.take() {
                    if let Some(idx) = pending.defer_single_select {
                        self.handle_hit_action(HitAction::FileRow(idx));
                        need_redraw = true;
                    }
                }
                if self.state.active_slider.take().is_some()
                    || self.state.active_resize.take().is_some()
                {
                    self.flush_dwm_and_config(true);
                    need_redraw = true;
                }
                if need_redraw {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Middle,
                ..
            } => {
                if self.state.confirm_delete_paths.is_some()
                    || self.state.compress_modal.is_some()
                    || self.state.palette_open
                {
                    return;
                }
                let (mx, my) = self.state.mouse_pos;
                let mid_hit = self
                    .state
                    .hit_boxes
                    .iter()
                    .rev()
                    .find(|hb| hb.contains(mx, my))
                    .map(|hb| hb.action.clone());
                if let Some(action) = mid_hit {
                    match action {
                        HitAction::SwitchTab(idx) => {
                            self.close_tab(idx);
                        }
                        HitAction::FileRow(idx) => {
                            if let Some(entry) = self.state.entries.get(idx) {
                                if entry.flags.is_dir() {
                                    self.open_in_new_tab(entry.full_path.clone());
                                }
                            }
                        }
                        HitAction::SidebarItem(idx) => {
                            if let Some(loc) = self.state.sidebar.get(idx) {
                                self.open_in_new_tab(loc.path.clone());
                            }
                        }
                        HitAction::NavigatePath(p) | HitAction::OpenPath(p) => {
                            if p.is_dir()
                                || is_home_path(&p)
                                || is_recycle_bin_path(&p)
                                || is_options_path(&p)
                            {
                                self.open_in_new_tab(p);
                            }
                        }
                        _ => {}
                    }
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button:
                    btn @ (MouseButton::Back
                    | MouseButton::Forward
                    | MouseButton::Other(4)
                    | MouseButton::Other(5)),
                ..
            } => {
                if self.state.confirm_delete_paths.is_some()
                    || self.state.compress_modal.is_some()
                {
                    return;
                }
                self.state.context_menu = None;
                self.state.palette_open = false;
                self.state.path_edit = None;
                self.state.rename_active = None;
                let action = match btn {
                    MouseButton::Back | MouseButton::Other(4) => HitAction::NavBack,
                    _ => HitAction::NavForward,
                };
                self.handle_hit_action(action);
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if self.state.confirm_delete_paths.is_some()
                    || self.state.compress_modal.is_some()
                    || self.state.finder_open
                {
                    return;
                }
                self.state.view_menu_open = false;
                let (mx, my) = self.state.mouse_pos;
                self.state.search_focused = false;
                self.state.rename_active = None;

                enum RightHit {
                    Row(usize),
                    QuickAccess(PathBuf),
                    Recent(PathBuf),
                }

                let hit = self.state.hit_boxes.iter().rev().find_map(|hb| {
                    if !hb.contains(mx, my) {
                        return None;
                    }
                    match &hb.action {
                        HitAction::FileRow(idx) => Some(RightHit::Row(*idx)),
                        HitAction::OpenPath(p) => Some(RightHit::QuickAccess(p.clone())),
                        HitAction::OpenRecentFile(p) => Some(RightHit::Recent(p.clone())),
                        HitAction::NavigatePath(p)
                            if !is_home_path(p) && !is_recycle_bin_path(p) =>
                        {
                            Some(RightHit::QuickAccess(p.clone()))
                        }
                        HitAction::SidebarItem(idx) => self.state.sidebar.get(*idx).and_then(|loc| {
                            if is_home_path(&loc.path) || is_recycle_bin_path(&loc.path) {
                                None
                            } else {
                                Some(RightHit::QuickAccess(loc.path.clone()))
                            }
                        }),
                        _ => None,
                    }
                });

                match hit {
                    Some(RightHit::Row(idx)) => {
                        if !self.state.selected.contains(&idx) {
                            self.state.selected.clear();
                            self.state.selected.insert(idx);
                        }
                        self.state.focused_idx = Some(idx);
                        self.state.context_menu = Some(ContextMenuState {
                            x: mx,
                            y: my,
                            target_row: Some(idx),
                            target_path: None,
                            from_recent: false,
                        });
                    }
                    Some(RightHit::QuickAccess(p)) => {
                        self.state.context_menu = Some(ContextMenuState {
                            x: mx,
                            y: my,
                            target_row: None,
                            target_path: Some(p),
                            from_recent: false,
                        });
                    }
                    Some(RightHit::Recent(p)) => {
                        self.state.context_menu = Some(ContextMenuState {
                            x: mx,
                            y: my,
                            target_row: None,
                            target_path: Some(p),
                            from_recent: true,
                        });
                    }
                    None if !self.state.is_home()
                        && !self.state.is_options()
                        && self
                            .last_layout
                            .is_some_and(|l| l.list_body.contains(mx, my) && my < l.status_pill.y) =>
                    {
                        self.state.context_menu = Some(ContextMenuState {
                            x: mx,
                            y: my,
                            target_row: None,
                            target_path: None,
                            from_recent: false,
                        });
                    }
                    None => {
                        self.state.context_menu = None;
                    }
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (mx, my) = self.state.mouse_pos;
                if let Some(gfx) = &self.gfx {
                    let (w, h) = gfx.size();
                    if w > 0 && h > 0 {
                        self.state.click_uv =
                            [(mx / w as f32).clamp(0.0, 1.0), (my / h as f32).clamp(0.0, 1.0)];
                        self.state.click_age = 0.0;
                    }
                }
                let clicked = self
                    .state
                    .hit_boxes
                    .iter()
                    .rev()
                    .find(|hb| hb.contains(mx, my))
                    .map(|hb| hb.action.clone());
                if let Some(action) = clicked {
                    if self.state.confirm_delete_paths.is_some()
                        && !matches!(
                            action,
                            HitAction::ConfirmDeletePermanent | HitAction::CancelDeleteConfirm
                        )
                    {
                        self.request_redraw();
                        return;
                    }
                    if self.state.compress_modal.is_some()
                        && !matches!(
                            action,
                            HitAction::SetCompressFormat(_)
                                | HitAction::ConfirmCompress
                                | HitAction::CancelCompress
                                | HitAction::Noop
                        )
                    {
                        self.request_redraw();
                        return;
                    }
                    if !matches!(action, HitAction::ContextAction(_)) {
                        self.state.context_menu = None;
                    }
                    if !matches!(
                        action,
                        HitAction::ToggleViewMenu
                            | HitAction::Setting(SettingAction::SetViewMode(_))
                            | HitAction::Noop
                    ) {
                        self.state.view_menu_open = false;
                    }
                    if !matches!(action, HitAction::FocusPathEdit) {
                        self.state.path_edit = None;
                    }
                    if let HitAction::FileRow(idx) = action {
                        let allow_drag = !self.state.is_home()
                            && !self.state.is_recycle_bin()
                            && !self.state.is_options();
                        let preserve_multi = allow_drag
                            && !self.modifiers.control_key()
                            && !self.modifiers.shift_key()
                            && self.state.selected.contains(&idx)
                            && self.state.selected.len() > 1;
                        if preserve_multi {
                            let sources = self.state.selected_paths();
                            if !sources.is_empty() {
                                self.pending_drag = Some(PendingDrag {
                                    start_pos: (mx, my),
                                    label: Self::format_drag_label(&sources),
                                    sources,
                                    defer_single_select: Some(idx),
                                });
                            }
                        } else {
                            self.handle_hit_action(action);
                            if allow_drag && !self.modifiers.shift_key() && !self.modifiers.control_key() {
                                let sources = self.state.selected_paths();
                                if !sources.is_empty() {
                                    self.pending_drag = Some(PendingDrag {
                                        start_pos: (mx, my),
                                        label: Self::format_drag_label(&sources),
                                        sources,
                                        defer_single_select: None,
                                    });
                                }
                            }
                        }
                    } else {
                        self.pending_drag = None;
                        self.handle_hit_action(action);
                    }
                    if self.should_exit {
                        self.begin_clean_shutdown(event_loop);
                        return;
                    }
                } else {
                    if self.state.confirm_delete_paths.is_some()
                        || self.state.compress_modal.is_some()
                    {
                        self.request_redraw();
                        return;
                    }
                    self.state.context_menu = None;
                    self.state.view_menu_open = false;
                    self.state.finder_open = false;
                    self.state.path_edit = None;
                    self.state.search_focused = false;
                }
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.handle_key_press(&event);
                self.flush_dwm_and_config(true);
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if self.should_exit {
                    return;
                }
                let Some(win) = &self.window else {
                    return;
                };
                if win.is_minimized() == Some(true) {
                    self.needs_anim_redraw = false;
                    return;
                }
                let inner = win.inner_size();
                if inner.width == 0 || inner.height == 0 {
                    return;
                }
                let list_h = self.last_layout.map_or(500.0, |l| l.list_body.h);
                let now = Instant::now();
                let dt = now.duration_since(self.last_anim_step).as_secs_f32();
                self.last_anim_step = now;
                let still_animating = self.state.step_animations(dt, list_h);

                if let Some(gfx) = &mut self.gfx {
                    if gfx.size() != (inner.width, inner.height) {
                        gfx.resize(inner.width, inner.height);
                    }
                    let (w, h) = gfx.size();
                    let (draw_list, layout) =
                        build_frame(&mut self.state, &self.fs, gfx, w as f32, h as f32);
                    if let Some(ch) = &self.caption_hits {
                        let mut guard = ch.write();
                        guard.titlebar_height = layout.toolbar.y + 40.0;
                        guard
                            .interactive_rects
                            .clone_from(&self.state.caption_interactive_rects);
                    }
                    self.last_layout = Some(layout);
                    if let Err(err) = gfx.render(&draw_list) {
                        error!(error = %err, "Render error");
                    }

                    // Update frame-time telemetry & automatic GPU quality fallback.
                    self.state.last_frame_ms = gfx.rolling_frame_ms;
                    if self.state.config.appearance.auto_gpu_fallback
                        && !self.state.config.appearance.reduced_transparency
                    {
                        if gfx.rolling_frame_ms > 18.0 {
                            self.state.slow_frame_streak =
                                self.state.slow_frame_streak.saturating_add(1);
                            if self.state.slow_frame_streak >= 12 {
                                self.state.gpu_fallback_active = true;
                            }
                        } else if gfx.rolling_frame_ms < 10.0 && self.state.gpu_fallback_active {
                            self.state.slow_frame_streak =
                                self.state.slow_frame_streak.saturating_sub(1);
                            if self.state.slow_frame_streak == 0 {
                                self.state.gpu_fallback_active = false;
                            }
                        }
                    }
                }
                let tab_anim_pending = !self.state.config.appearance.reduced_motion
                    && (!self.state.closing_tabs.is_empty()
                        || self.state.tabs.iter().any(|t| (1.0 - t.open_anim).abs() >= 0.008)
                        || (1.0 - self.state.tab_content_anim).abs() >= 0.01
                        || (1.0 - self.state.options_subtab_anim).abs() >= 0.008
                        || (self.state.finder_open && self.state.finder_anim < 0.995)
                        || (!self.state.finder_open && self.state.finder_anim > 0.005)
                        || (self.state.view_menu_open && self.state.view_menu_anim < 0.995)
                        || (!self.state.view_menu_open && self.state.view_menu_anim > 0.005)
                        || self.state.options_pill_target.is_some_and(|(ox, ow)| {
                            (ox - self.state.options_pill_anim_x).abs() > 0.4
                                || (ow - self.state.options_pill_anim_w).abs() > 0.4
                        })
                        || self.state.tab_active_target.is_some_and(|(tx, tw)| {
                            (tx - self.state.tab_active_anim_x).abs() > 0.4
                                || (tw - self.state.tab_active_anim_w).abs() > 0.4
                        }));
                let glow_anim_pending = !self.state.config.appearance.reduced_motion
                    && !self.state.config.appearance.reduced_transparency
                    && !self.state.gpu_fallback_active
                    && self.state.config.appearance.glowing_gradient_borders;
                let any_anim = still_animating || tab_anim_pending || glow_anim_pending;
                self.needs_anim_redraw = any_anim;
                if any_anim {
                    let active_ui = tab_anim_pending
                        || (self.state.target_scroll_y - self.state.scroll_y).abs() > 0.5
                        || self.state.pointer_energy > 0.02
                        || self.state.click_age < 1.65;
                    let interval_ms = if active_ui { 8 } else { 16 };
                    self.next_anim_frame = Instant::now() + Duration::from_millis(interval_ms);
                }
            }
            _ => {}
        }
    }
}

impl WynxApp {
    fn handle_key_press(&mut self, event: &winit::event::KeyEvent) {
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        let alt = self.modifiers.alt_key();

        if self.state.confirm_delete_paths.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    self.handle_hit_action(HitAction::ConfirmDeletePermanent);
                }
                Key::Named(NamedKey::Escape) => {
                    self.handle_hit_action(HitAction::CancelDeleteConfirm);
                }
                _ => {}
            }
            return;
        }

        if self.state.compress_modal.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    self.handle_hit_action(HitAction::ConfirmCompress);
                }
                Key::Named(NamedKey::Escape) => {
                    self.handle_hit_action(HitAction::CancelCompress);
                }
                Key::Named(NamedKey::Backspace) => {
                    if let Some(modal) = &mut self.state.compress_modal {
                        modal.name.pop();
                    }
                }
                _ => {
                    if let (false, Some(txt)) = (ctrl || alt, &event.text) {
                        if let Some(modal) = &mut self.state.compress_modal {
                            for ch in txt.chars().filter(|c| {
                                !c.is_control()
                                    && !matches!(
                                        c,
                                        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                                    )
                            }) {
                                if modal.name.chars().count() < 120 {
                                    modal.name.push(ch);
                                }
                            }
                        }
                    }
                }
            }
            return;
        }

        if let Some((idx, mut buf)) = self.state.rename_active.take() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    if !buf.is_empty() {
                        if let Some(row) = self.state.entries.get(idx) {
                            self.fs.submit(OpKind::Rename {
                                path: row.full_path.clone(),
                                new_name: buf,
                            });
                            self.refresh_current_dir();
                        }
                    }
                }
                Key::Named(NamedKey::Escape) => {}
                Key::Named(NamedKey::Backspace) => {
                    buf.pop();
                    self.state.rename_active = Some((idx, buf));
                }
                _ => {
                    if let Some(txt) = &event.text {
                        for ch in txt.chars().filter(|c| !c.is_control()) {
                            buf.push(ch);
                        }
                    }
                    self.state.rename_active = Some((idx, buf));
                }
            }
            return;
        }

        if ctrl {
            if matches!(event.logical_key, Key::Named(NamedKey::Tab)) {
                let n = self.state.tabs.len();
                if n > 1 {
                    let next = if shift {
                        (self.state.active_tab + n - 1) % n
                    } else {
                        (self.state.active_tab + 1) % n
                    };
                    self.switch_tab(next);
                }
                return;
            }
            match event.physical_key {
                PhysicalKey::Code(KeyCode::NumpadAdd) | PhysicalKey::Code(KeyCode::Equal) => {
                    let sz = self.state.adjust_icon_size(4.0);
                    self.state.status_message = Self::format_zoom_status(sz);
                    return;
                }
                PhysicalKey::Code(KeyCode::NumpadSubtract) | PhysicalKey::Code(KeyCode::Minus) => {
                    let sz = self.state.adjust_icon_size(-4.0);
                    self.state.status_message = Self::format_zoom_status(sz);
                    return;
                }
                PhysicalKey::Code(KeyCode::Digit0) | PhysicalKey::Code(KeyCode::Numpad0) => {
                    let sz = self.state.reset_icon_size();
                    self.state.status_message = Self::format_zoom_status(sz);
                    return;
                }
                _ => {}
            }
            if let Some(txt) = event.text.as_deref() {
                if txt == "+" || txt == "=" {
                    let sz = self.state.adjust_icon_size(4.0);
                    self.state.status_message = Self::format_zoom_status(sz);
                    return;
                }
                if txt == "-" || txt == "_" {
                    let sz = self.state.adjust_icon_size(-4.0);
                    self.state.status_message = Self::format_zoom_status(sz);
                    return;
                }
            }
            if let Key::Character(c) = &event.logical_key {
                match c.to_ascii_lowercase().as_str() {
                    "+" | "=" => {
                        let sz = self.state.adjust_icon_size(4.0);
                        self.state.status_message = Self::format_zoom_status(sz);
                        return;
                    }
                    "-" | "_" => {
                        let sz = self.state.adjust_icon_size(-4.0);
                        self.state.status_message = Self::format_zoom_status(sz);
                        return;
                    }
                    "0" => {
                        let sz = self.state.reset_icon_size();
                        self.state.status_message = Self::format_zoom_status(sz);
                        return;
                    }
                    "," => {
                        self.handle_hit_action(HitAction::ToggleSettings);
                        return;
                    }
                    "i" => {
                        self.handle_hit_action(HitAction::ToggleInspector);
                        return;
                    }
                    "k" => {
                        self.handle_hit_action(HitAction::TogglePalette);
                        return;
                    }
                    "l" => {
                        self.handle_hit_action(HitAction::FocusPathEdit);
                        return;
                    }
                    "f" => {
                        self.handle_hit_action(HitAction::FocusSearch);
                        return;
                    }
                    "h" => {
                        self.handle_hit_action(HitAction::Setting(SettingAction::ToggleShowHidden));
                        return;
                    }
                    "a" if self.state.search_focused => {
                        self.state.search_select_all();
                        return;
                    }
                    "a" if self.state.path_edit.is_none()
                        && !self.state.search_focused
                        && !self.state.is_home()
                        && !self.state.is_options() =>
                    {
                        let len = self.state.entries.len();
                        if len > 0 {
                            self.state.selected.clear();
                            for i in 0..len {
                                self.state.selected.insert(i);
                            }
                            self.state.selection_anchor.get_or_insert(0);
                            self.state.focused_idx.get_or_insert(0);
                            self.state.status_message = format!("Selected all {len} items");
                        }
                        return;
                    }
                    "c" if self.state.search_focused => {
                        let txt = self
                            .state
                            .search_selected_text()
                            .unwrap_or(&self.state.search_text);
                        if !txt.is_empty() {
                            let _ = copy_text_to_clipboard(txt);
                        }
                        return;
                    }
                    "c" => {
                        self.copy_selected_to_clipboard(false);
                        return;
                    }
                    "x" if self.state.search_focused => {
                        let txt = self
                            .state
                            .search_selected_text()
                            .unwrap_or(&self.state.search_text)
                            .to_string();
                        if !txt.is_empty() {
                            let _ = copy_text_to_clipboard(&txt);
                            if self.state.search_selection_range().is_some() {
                                self.state.search_backspace(false);
                            } else {
                                self.state.clear_search_input();
                            }
                            self.trigger_search();
                        }
                        return;
                    }
                    "x" => {
                        self.copy_selected_to_clipboard(true);
                        return;
                    }
                    "v" if self.state.search_focused => {
                        if let Some(pasted) = read_text_from_clipboard() {
                            let clean: String = pasted
                                .chars()
                                .filter(|c| !c.is_control() || *c == ' ')
                                .collect();
                            if !clean.is_empty() {
                                self.state.search_insert_str(&clean);
                                self.trigger_search();
                            }
                        }
                        return;
                    }
                    "v" => {
                        self.paste_from_clipboard();
                        return;
                    }
                    "z" => {
                        let _ = self.fs.undo();
                        self.refresh_current_dir();
                        return;
                    }
                    "y" => {
                        let _ = self.fs.redo();
                        self.refresh_current_dir();
                        return;
                    }
                    "n" if shift => {
                        self.handle_hit_action(HitAction::NewFolder);
                        return;
                    }
                    "r" => {
                        self.refresh_current_dir();
                        return;
                    }
                    "t" => {
                        self.open_in_new_tab(PathBuf::from(HOME_SENTINEL));
                        return;
                    }
                    "w" => {
                        self.close_tab(self.state.active_tab);
                        return;
                    }
                    _ => {}
                }
            }
        }

        if alt {
            if let Key::Character(c) = &event.logical_key {
                if c.eq_ignore_ascii_case("d") {
                    self.handle_hit_action(HitAction::FocusPathEdit);
                    return;
                }
            }
        }

        if let Some(mut buf) = self.state.path_edit.take() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    let resolved = resolve_custom_dir(&buf);
                    if resolved.is_dir()
                        || is_home_path(&resolved)
                        || is_recycle_bin_path(&resolved)
                        || is_options_path(&resolved)
                    {
                        self.navigate_to(resolved, true);
                    } else {
                        self.state.status_message =
                            format!("Directory not found: {}", resolved.display());
                        self.state.path_edit = Some(buf);
                    }
                }
                Key::Named(NamedKey::Escape) => {}
                Key::Named(NamedKey::Backspace) => {
                    if ctrl {
                        buf.clear();
                    } else {
                        buf.pop();
                    }
                    self.state.path_edit = Some(buf);
                }
                Key::Named(NamedKey::Space) => {
                    buf.push(' ');
                    self.state.path_edit = Some(buf);
                }
                _ => {
                    if ctrl {
                        if let Key::Character(c) = &event.logical_key {
                            if c.eq_ignore_ascii_case("u") {
                                buf.clear();
                            }
                        }
                    } else if let Some(txt) = &event.text {
                        for ch in txt.chars().filter(|c| !c.is_control()) {
                            buf.push(ch);
                        }
                    }
                    self.state.path_edit = Some(buf);
                }
            }
            return;
        }

        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
            if self.state.drag_state.take().is_some() {
                self.pending_drag = None;
                self.external_hover_paths.clear();
                return;
            }
            if self.state.context_menu.take().is_some() {
                return;
            }
            if self.state.finder_open {
                self.state.finder_open = false;
                self.state.search_focused = false;
                return;
            }
            if self.state.view_menu_open {
                self.state.view_menu_open = false;
                return;
            }
            if self.state.palette_open {
                self.state.palette_open = false;
                return;
            }
        }

        if self.state.search_focused {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.state.finder_open = false;
                    self.state.search_focused = false;
                    self.state.search_sel_anchor = None;
                }
                Key::Named(NamedKey::ArrowLeft) => {
                    if ctrl {
                        self.state.search_step_word(false, shift);
                    } else {
                        self.state.search_step_char(-1, shift);
                    }
                }
                Key::Named(NamedKey::ArrowRight) => {
                    if ctrl {
                        self.state.search_step_word(true, shift);
                    } else {
                        self.state.search_step_char(1, shift);
                    }
                }
                Key::Named(NamedKey::Home) => {
                    self.state.search_move_cursor(0, shift);
                }
                Key::Named(NamedKey::End) => {
                    let end = self.state.search_text.len();
                    self.state.search_move_cursor(end, shift);
                }
                Key::Named(NamedKey::Backspace) => {
                    self.state.search_backspace(ctrl);
                    self.trigger_search();
                }
                Key::Named(NamedKey::Delete) => {
                    self.state.search_delete_forward(ctrl);
                    self.trigger_search();
                }
                Key::Named(NamedKey::Enter) => {
                    let trimmed = self.state.search_text.trim().to_string();
                    if !trimmed.is_empty()
                        && (!self.state.search_active || self.state.search_results_query != trimmed)
                    {
                        self.trigger_search();
                    }
                    self.state.finder_open = false;
                    self.state.search_focused = false;
                    self.state.search_sel_anchor = None;
                }
                Key::Named(NamedKey::Space) => {
                    self.state.search_insert_str(" ");
                    self.trigger_search();
                }
                _ if !ctrl && !alt => {
                    if let Some(txt) = &event.text {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            self.state.search_insert_str(&clean);
                            self.trigger_search();
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        let list_h = self.last_layout.map_or(500.0, |l| l.list_body.h);
        let len = self.state.entries.len();

        match &event.logical_key {
            Key::Named(NamedKey::ArrowDown) if len > 0 => {
                let next = self.state.focused_idx.map_or(0, |i| (i + 1).min(len - 1));
                if shift {
                    let anchor = self
                        .state
                        .selection_anchor
                        .or(self.state.focused_idx)
                        .unwrap_or(0);
                    self.state.selected.clear();
                    for i in anchor.min(next)..=anchor.max(next) {
                        self.state.selected.insert(i);
                    }
                    self.state.selection_anchor = Some(anchor);
                } else {
                    self.state.selected.clear();
                    self.state.selected.insert(next);
                    self.state.selection_anchor = Some(next);
                }
                self.state.focused_idx = Some(next);
                self.state.ensure_visible(next, list_h);
            }
            Key::Named(NamedKey::ArrowUp) if len > 0 => {
                let prev = self.state.focused_idx.map_or(0, |i| i.saturating_sub(1));
                if shift {
                    let anchor = self
                        .state
                        .selection_anchor
                        .or(self.state.focused_idx)
                        .unwrap_or(0);
                    self.state.selected.clear();
                    for i in anchor.min(prev)..=anchor.max(prev) {
                        self.state.selected.insert(i);
                    }
                    self.state.selection_anchor = Some(anchor);
                } else {
                    self.state.selected.clear();
                    self.state.selected.insert(prev);
                    self.state.selection_anchor = Some(prev);
                }
                self.state.focused_idx = Some(prev);
                self.state.ensure_visible(prev, list_h);
            }
            Key::Named(NamedKey::Enter) => {
                if alt {
                    if let Some(p) = self.state.selected_paths().into_iter().next() {
                        self.fs.open_properties(p);
                    }
                } else if let Some(idx) = self.state.focused_idx {
                    self.activate_row(idx);
                }
            }
            Key::Named(NamedKey::Backspace) => {
                self.handle_hit_action(HitAction::NavUp);
            }
            Key::Named(NamedKey::F2) => {
                if let Some(idx) = self.state.focused_idx {
                    if let Some(row) = self.state.entries.get(idx) {
                        self.state.rename_active = Some((idx, row.name.clone()));
                    }
                }
            }
            Key::Named(NamedKey::F5) => {
                self.handle_hit_action(HitAction::RefreshDir);
            }
            Key::Named(NamedKey::Delete) => {
                let paths = self.state.selected_paths();
                if !paths.is_empty() {
                    self.submit_delete(paths, shift);
                }
            }
            _ => {}
        }
    }
}

const WYNX_APP_USER_MODEL_ID: &str = "AaryanMaurya.WynxExp.1";

fn configure_taskbar_identity(window: &Window) {
    let Some(hwnd) = extract_hwnd(window) else {
        return;
    };
    unsafe {
        if let Ok(hmod) = GetModuleHandleW(None) {
            let hinst = HINSTANCE(hmod.0);
            let big_w = GetSystemMetrics(SM_CXICON).max(32);
            let big_h = GetSystemMetrics(SM_CYICON).max(32);
            if let Ok(hbig) = LoadImageW(
                hinst,
                PCWSTR(1usize as *const u16),
                IMAGE_ICON,
                big_w,
                big_h,
                LR_SHARED,
            ) {
                let _ = SetClassLongPtrW(hwnd, GCLP_HICON, hbig.0 as isize);
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(hbig.0 as isize));
            }
            let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
            let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);
            if let Ok(hsmall) = LoadImageW(
                hinst,
                PCWSTR(1usize as *const u16),
                IMAGE_ICON,
                sm_w,
                sm_h,
                LR_SHARED,
            ) {
                let _ = SetClassLongPtrW(hwnd, GCLP_HICONSM, hsmall.0 as isize);
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(hsmall.0 as isize),
                );
            }
        }

        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) {
            let id_prop = PROPVARIANT::from(WYNX_APP_USER_MODEL_ID);
            let _ = store.SetValue(&PKEY_AppUserModel_ID, &id_prop);

            let name_prop = PROPVARIANT::from("WynxExp");
            let _ = store.SetValue(&PKEY_AppUserModel_RelaunchDisplayNameResource, &name_prop);

            if let Ok(exe) = std::env::current_exe() {
                let exe_str = exe.display().to_string();
                let cmd_prop = PROPVARIANT::from(exe_str.as_str());
                let _ = store.SetValue(&PKEY_AppUserModel_RelaunchCommand, &cmd_prop);

                let icon_res = format!("{exe_str},0");
                let icon_prop = PROPVARIANT::from(icon_res.as_str());
                let _ = store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &icon_prop);
            }
            let _ = store.Commit();
        }
    }
}

fn make_window_icon() -> Option<Icon> {
    let (w, h, rgba) = wynx_ui::build_wynx_brand_logo_rgba();
    Icon::from_rgba(rgba, w, h).ok()
}

fn resolve_custom_dir(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.eq_ignore_ascii_case("home") || trimmed.eq_ignore_ascii_case(HOME_SENTINEL) {
        return PathBuf::from(HOME_SENTINEL);
    }
    if trimmed.eq_ignore_ascii_case("options")
        || trimmed.eq_ignore_ascii_case("settings")
        || trimmed.eq_ignore_ascii_case(OPTIONS_SENTINEL)
    {
        return PathBuf::from(OPTIONS_SENTINEL);
    }
    if trimmed.eq_ignore_ascii_case("recycle bin")
        || trimmed.eq_ignore_ascii_case("trash")
        || trimmed.eq_ignore_ascii_case(RECYCLE_BIN_SENTINEL)
    {
        return PathBuf::from(RECYCLE_BIN_SENTINEL);
    }
    if trimmed == "~" {
        if let Ok(home) = std::env::var("USERPROFILE") {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        if let Ok(home) = std::env::var("USERPROFILE") {
            return PathBuf::from(home).join(rest);
        }
    }
    // Handle bare drive letter like "C:" -> "C:\"
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return PathBuf::from(format!("{trimmed}\\"));
    }
    PathBuf::from(trimmed)
}

fn map_backdrop(mode: BackdropMode) -> DwmBackdrop {
    match mode {
        BackdropMode::Mica => DwmBackdrop::Mica,
        BackdropMode::Acrylic => DwmBackdrop::Acrylic,
        BackdropMode::MicaAlt => DwmBackdrop::MicaAlt,
        BackdropMode::None => DwmBackdrop::None,
    }
}

fn build_sidebar_locations_fast() -> Vec<SidebarLocation> {
    let mut locs = Vec::new();
    locs.push(SidebarLocation {
        label: "Home".to_string(),
        path: PathBuf::from(HOME_SENTINEL),
        is_drive: false,
    });
    if let Ok(home) = std::env::var("USERPROFILE") {
        let hp = PathBuf::from(&home);
        for name in ["Desktop", "Downloads", "Documents", "Pictures"] {
            let p = hp.join(name);
            if p.exists() {
                locs.push(SidebarLocation {
                    label: name.to_string(),
                    path: p,
                    is_drive: false,
                });
            }
        }
    }
    locs.push(SidebarLocation {
        label: "Recycle Bin".to_string(),
        path: PathBuf::from(RECYCLE_BIN_SENTINEL),
        is_drive: false,
    });
    locs
}

fn discover_drive_locations() -> Vec<SidebarLocation> {
    let mut locs = Vec::new();
    if let Ok(vols) = discover_volumes() {
        for v in vols {
            let label = if v.label.is_empty() {
                format!("Drive ({})", v.root.trim_end_matches('\\'))
            } else {
                format!("{} ({})", v.label, v.root.trim_end_matches('\\'))
            };
            locs.push(SidebarLocation {
                label,
                path: PathBuf::from(v.root),
                is_drive: true,
            });
        }
    }
    locs
}

fn spawn_volume_monitor(
    proxy: EventLoopProxy<AppEvent>,
    signal: Arc<(Mutex<u64>, Condvar)>,
    stop: Arc<AtomicBool>,
) {
    std::thread::Builder::new()
        .name("wynx-volume-watch".into())
        .spawn(move || {
            let snapshot_key = |drives: &[SidebarLocation]| -> Vec<(String, String)> {
                drives
                    .iter()
                    .map(|d| (d.path.to_string_lossy().into_owned(), d.label.clone()))
                    .collect()
            };

            let mut last_mask = unsafe { GetLogicalDrives() };
            let initial_drives = discover_drive_locations();
            let mut last_snap = snapshot_key(&initial_drives);
            if !initial_drives.is_empty() {
                let _ = proxy.send_event(AppEvent::VolumesDiscovered(initial_drives));
            }

            let mut seen_seq = 0u64;
            let mut pending_followup = false;

            while !stop.load(Ordering::Acquire) {
                let timeout = if pending_followup {
                    Duration::from_millis(650)
                } else {
                    Duration::from_millis(1500)
                };
                let (lock, cvar) = &*signal;
                let woken_by_device = {
                    let guard = match lock.lock() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if *guard != seen_seq {
                        seen_seq = *guard;
                        true
                    } else {
                        let (guard_after, _) = match cvar.wait_timeout(guard, timeout) {
                            Ok(res) => res,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        if *guard_after != seen_seq {
                            seen_seq = *guard_after;
                            true
                        } else {
                            false
                        }
                    }
                };

                if stop.load(Ordering::Acquire) {
                    break;
                }

                if woken_by_device {
                    // Brief settle delay so Windows finishes assigning the drive letter & label.
                    std::thread::sleep(Duration::from_millis(300));
                    if let Ok(guard) = lock.lock() {
                        seen_seq = *guard;
                    }
                    pending_followup = true;
                } else {
                    pending_followup = false;
                }

                let cur_mask = unsafe { GetLogicalDrives() };
                if woken_by_device || cur_mask != last_mask {
                    last_mask = cur_mask;
                    let drives = discover_drive_locations();
                    let snap = snapshot_key(&drives);
                    if snap != last_snap {
                        last_snap = snap;
                        let _ = proxy.send_event(AppEvent::VolumesDiscovered(drives));
                    }
                }
            }
        })
        .ok();
}

fn matches_view_filter(row: &ExplorerRow, filter: ViewFilter) -> bool {
    match filter {
        ViewFilter::All => true,
        ViewFilter::DirsOnly => row.flags.is_dir(),
        ViewFilter::FilesOnly => !row.flags.is_dir(),
    }
}

fn read_text_from_clipboard() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(handle.0)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(handle.0));
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

fn copy_text_to_clipboard(text: &str) -> Result<()> {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(HWND::default())?;
        let copy_res = (|| -> Result<()> {
            EmptyClipboard()?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)?;
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                let _ = GlobalFree(hmem);
                anyhow::bail!("GlobalLock returned null");
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            if let Err(err) = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)) {
                let _ = GlobalFree(hmem);
                return Err(err.into());
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        copy_res
    }
}

fn open_with_default(path: &Path) -> Result<()> {
    let verb_w: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file_w: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        hInstApp: HINSTANCE::default(),
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info)? };
    Ok(())
}

fn open_with_app_picker(path: &Path) -> Result<()> {
    let file_w: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let co_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let info = OPENASINFO {
            pcszFile: PCWSTR(file_w.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        let res = SHOpenWithDialog(HWND::default(), &info);
        if co_ok {
            CoUninitialize();
        }
        if let Err(err) = res {
            // 0x800704C7 == ERROR_CANCELLED: user dismissed the Open With picker normally.
            if err.code().0 as u32 != 0x8007_04C7 {
                return Err(err.into());
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "wynx_app=info,wynx_fs=info,wynx_gfx=warn".into()),
        )
        .init();

    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("AaryanMaurya.WynxExp.1"));
    }

    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let mut app = WynxApp::new(proxy)?;
    info!(author = WYNXEXP_AUTHOR, repo = WYNXEXP_REPOSITORY, "Starting WynxExp desktop shell");
    event_loop.run_app(&mut app)?;
    if let Some(rt) = app.rt.take() {
        rt.shutdown_background();
    }
    drop(app);
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_custom_paths_cleanly() {
        assert_eq!(resolve_custom_dir("C:"), PathBuf::from("C:\\"));
        assert_eq!(
            resolve_custom_dir("  \"C:\\Windows\\System32\"  "),
            PathBuf::from("C:\\Windows\\System32")
        );
    }
}
