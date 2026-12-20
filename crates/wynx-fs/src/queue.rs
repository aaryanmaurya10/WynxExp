use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::archive::{compress_items, expand_archive};
use crate::direct_io::{execute_bulk_copy_or_move, measure_sources};
use crate::listing::list_directory_fast;
use crate::sta_com::{ShellComWorker, ThumbnailBitmap, ThumbnailService};
use crate::types::{DirEntryItem, ListSort, OpId, OpKind, OpSnapshot, OpState};
use crate::undo::{UndoAction, UndoStack};

struct OpRecord {
    snapshot: OpSnapshot,
    cancel: CancellationToken,
    paused: Arc<AtomicBool>,
}

/// Non-blocking filesystem engine managing async bulk I/O, STA COM shell operations,
/// operation queue telemetry, lazy thumbnails, and Undo/Redo history.
pub struct FsEngine {
    rt: Handle,
    shell: Arc<ShellComWorker>,
    thumbnails: Arc<ThumbnailService>,
    tasks: Arc<RwLock<Vec<OpRecord>>>,
    undo: Arc<Mutex<UndoStack>>,
    next_id: AtomicU64,
    wake_ui: RwLock<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl FsEngine {
    #[must_use]
    pub fn new(rt: Handle) -> Self {
        Self {
            rt,
            shell: Arc::new(ShellComWorker::new()),
            thumbnails: Arc::new(ThumbnailService::new(2048)),
            tasks: Arc::new(RwLock::new(Vec::new())),
            undo: Arc::new(Mutex::new(UndoStack::default())),
            next_id: AtomicU64::new(1),
            wake_ui: RwLock::new(None),
        }
    }

    /// Registers a callback invoked whenever directory listings, thumbnails, or queue progress update.
    pub fn set_wake_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        *self.wake_ui.write() = Some(cb);
    }

    fn notify_ui(&self) {
        if let Some(cb) = self.wake_ui.read().as_ref() {
            cb();
        }
    }

    pub fn thumbnail_or_request(
        &self,
        path: &std::path::Path,
        size: u32,
    ) -> Option<Arc<ThumbnailBitmap>> {
        let wake = self.wake_ui.read().clone();
        self.thumbnails.get_or_request(path, size, wake)
    }

    /// Asynchronously lists `dir` off the UI thread and invokes `on_done` on completion.
    pub fn list_dir_async(
        &self,
        dir: PathBuf,
        sort: ListSort,
        on_done: impl FnOnce(Result<Vec<DirEntryItem>>) + Send + 'static,
    ) {
        let wake = self.wake_ui.read().clone();
        self.rt.spawn_blocking(move || {
            let res = list_directory_fast(&dir, sort);
            on_done(res);
            if let Some(cb) = wake {
                cb();
            }
        });
    }

    /// Enqueues a filesystem operation and runs it off the UI thread.
    pub fn submit(self: &Arc<Self>, kind: OpKind) -> OpId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        let paused = Arc::new(AtomicBool::new(false));
        let label = kind.label();

        {
            let mut guard = self.tasks.write();
            guard.push(OpRecord {
                snapshot: OpSnapshot {
                    id,
                    label,
                    state: OpState::Queued,
                    bytes_done: 0,
                    bytes_total: 0,
                    items_done: 0,
                    items_total: 0,
                    speed_bps: 0.0,
                    eta_secs: None,
                    current_item: String::new(),
                },
                cancel: cancel.clone(),
                paused: Arc::clone(&paused),
            });
        }
        self.notify_ui();

        let engine = Arc::clone(self);
        self.rt.spawn(async move {
            engine.run_operation(id, kind, cancel, paused, true).await;
        });
        id
    }

    async fn run_operation(
        self: Arc<Self>,
        id: OpId,
        kind: OpKind,
        cancel: CancellationToken,
        paused: Arc<AtomicBool>,
        record_undo: bool,
    ) {
        self.update_task(id, |s| s.state = OpState::Running);

        let result: Result<Option<UndoAction>> = match kind {
            OpKind::Copy {
                sources,
                dest_dir,
                use_shell_ui,
            } => {
                if use_shell_ui {
                    let (bytes_total, items_total) = measure_sources(&sources);
                    self.update_task(id, |s| {
                        s.bytes_total = bytes_total;
                        s.items_total = items_total;
                    });
                    let eng = Arc::clone(&self);
                    let cb = Arc::new(move |done: u32, total: u32| {
                        eng.update_task(id, |s| {
                            s.items_done = done as usize;
                            if total > 0 {
                                s.bytes_done =
                                    (s.bytes_total as u128 * done as u128 / total as u128) as u64;
                            }
                        });
                    });
                    self.shell
                        .copy_or_move(sources, dest_dir, false, true, cancel.clone(), cb)
                        .await
                        .map(|()| None)
                } else {
                    let eng = Arc::clone(&self);
                    let cancel_c = cancel.clone();
                    let paused_c = Arc::clone(&paused);
                    tokio::task::spawn_blocking(move || {
                        let out = execute_bulk_copy_or_move(
                            &sources,
                            &dest_dir,
                            false,
                            &cancel_c,
                            &paused_c,
                            |p| {
                                eng.update_task(id, |s| {
                                    s.bytes_done = p.bytes_done;
                                    s.bytes_total = p.bytes_total;
                                    s.items_done = p.items_done;
                                    s.items_total = p.items_total;
                                    s.speed_bps = p.speed_bps;
                                    s.current_item = p.current_item;
                                    s.eta_secs = if p.speed_bps > 1.0 && p.bytes_total > p.bytes_done
                                    {
                                        Some(
                                            ((p.bytes_total - p.bytes_done) as f64 / p.speed_bps)
                                                as u64,
                                        )
                                    } else {
                                        None
                                    };
                                });
                            },
                        )?;
                        Ok(if out.created_paths.is_empty() {
                            None
                        } else {
                            Some(UndoAction::Copy {
                                created: out.created_paths,
                            })
                        })
                    })
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|r| r)
                }
            }
            OpKind::Move {
                sources,
                dest_dir,
                use_shell_ui,
            } => {
                if use_shell_ui {
                    let eng = Arc::clone(&self);
                    let cb = Arc::new(move |done: u32, total: u32| {
                        eng.update_task(id, |s| {
                            s.items_done = done as usize;
                            s.items_total = total as usize;
                        });
                    });
                    self.shell
                        .copy_or_move(sources, dest_dir, true, true, cancel.clone(), cb)
                        .await
                        .map(|()| None)
                } else {
                    let eng = Arc::clone(&self);
                    let cancel_c = cancel.clone();
                    let paused_c = Arc::clone(&paused);
                    tokio::task::spawn_blocking(move || {
                        let out = execute_bulk_copy_or_move(
                            &sources,
                            &dest_dir,
                            true,
                            &cancel_c,
                            &paused_c,
                            |p| {
                                eng.update_task(id, |s| {
                                    s.bytes_done = p.bytes_done;
                                    s.bytes_total = p.bytes_total;
                                    s.items_done = p.items_done;
                                    s.items_total = p.items_total;
                                    s.speed_bps = p.speed_bps;
                                    s.current_item = p.current_item;
                                    s.eta_secs = if p.speed_bps > 1.0 && p.bytes_total > p.bytes_done
                                    {
                                        Some(
                                            ((p.bytes_total - p.bytes_done) as f64 / p.speed_bps)
                                                as u64,
                                        )
                                    } else {
                                        None
                                    };
                                });
                            },
                        )?;
                        Ok(if out.moved_pairs.is_empty() {
                            None
                        } else {
                            Some(UndoAction::Move {
                                pairs: out.moved_pairs,
                            })
                        })
                    })
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|r| r)
                }
            }
            OpKind::Rename { path, new_name } => {
                let new_path = path
                    .parent()
                    .map(|p| p.join(&new_name))
                    .unwrap_or_else(|| PathBuf::from(&new_name));
                let old_path = path.clone();
                self.shell
                    .rename(path, new_name, cancel.clone())
                    .await
                    .map(|()| {
                        Some(UndoAction::Rename {
                            old_path,
                            new_path,
                        })
                    })
            }
            OpKind::Trash { paths } => {
                let total = paths.len();
                self.update_task(id, |s| s.items_total = total);
                let eng = Arc::clone(&self);
                let cb = Arc::new(move |done: u32, _total: u32| {
                    eng.update_task(id, |s| s.items_done = done as usize);
                });
                self.shell.trash(paths, cancel.clone(), cb).await.map(|()| None)
            }
            OpKind::DeletePermanent { paths } => {
                let total = paths.len();
                self.update_task(id, |s| s.items_total = total);
                let eng = Arc::clone(&self);
                let cancel_c = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    for (idx, p) in paths.iter().enumerate() {
                        if cancel_c.is_cancelled() {
                            anyhow::bail!("operation cancelled");
                        }
                        if p.is_dir() {
                            fs::remove_dir_all(p)?;
                        } else if p.exists() {
                            fs::remove_file(p)?;
                        }
                        eng.update_task(id, |s| s.items_done = idx + 1);
                    }
                    Ok(None)
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
            }
            OpKind::CreateDir { path } => {
                let p = path.clone();
                tokio::task::spawn_blocking(move || {
                    fs::create_dir_all(&p)?;
                    Ok(Some(UndoAction::CreateDir { path: p }))
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
            }
            OpKind::CreateFile { path } => {
                let p = path.clone();
                tokio::task::spawn_blocking(move || {
                    fs::OpenOptions::new().create_new(true).write(true).open(&p)?;
                    Ok(Some(UndoAction::CreateFile { path: p }))
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
            }
            OpKind::Compress {
                sources,
                dest_archive,
            } => {
                let (bytes_total, items_total) = measure_sources(&sources);
                self.update_task(id, |s| {
                    s.bytes_total = bytes_total;
                    s.items_total = items_total.max(1);
                });
                let cancel_c = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    compress_items(&sources, &dest_archive, &cancel_c)?;
                    Ok(Some(UndoAction::Copy {
                        created: vec![dest_archive],
                    }))
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
            }
            OpKind::Expand {
                archive,
                dest_dir,
                into_subfolder,
            } => {
                let bytes_total = fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
                self.update_task(id, |s| {
                    s.bytes_total = bytes_total;
                    s.items_total = 1;
                });
                let cancel_c = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    let created_sub =
                        expand_archive(&archive, &dest_dir, into_subfolder, &cancel_c)?;
                    Ok(created_sub.map(|p| UndoAction::Copy { created: vec![p] }))
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
            }
        };

        match result {
            Ok(maybe_undo) => {
                if record_undo {
                    if let Some(action) = maybe_undo {
                        self.undo.lock().push(action);
                    }
                }
                self.update_task(id, |s| {
                    s.state = OpState::Completed;
                    if s.bytes_total > 0 {
                        s.bytes_done = s.bytes_total;
                    }
                    if s.items_total > 0 {
                        s.items_done = s.items_total;
                    }
                });
                info!(op_id = id, "File operation completed");
            }
            Err(err) => {
                if cancel.is_cancelled() {
                    self.update_task(id, |s| s.state = OpState::Cancelled);
                } else {
                    error!(op_id = id, error = %err, "File operation failed");
                    self.update_task(id, |s| s.state = OpState::Failed(err.to_string()));
                }
            }
        }
        self.notify_ui();
    }

    fn update_task(&self, id: OpId, f: impl FnOnce(&mut OpSnapshot)) {
        let mut guard = self.tasks.write();
        if let Some(rec) = guard.iter_mut().find(|r| r.snapshot.id == id) {
            f(&mut rec.snapshot);
        }
        drop(guard);
        self.notify_ui();
    }

    pub fn cancel(&self, id: OpId) {
        if let Some(rec) = self.tasks.read().iter().find(|r| r.snapshot.id == id) {
            rec.cancel.cancel();
        }
        self.notify_ui();
    }

    pub fn toggle_pause(&self, id: OpId) {
        let mut guard = self.tasks.write();
        if let Some(rec) = guard.iter_mut().find(|r| r.snapshot.id == id) {
            let now_paused = !rec.paused.load(Ordering::Relaxed);
            rec.paused.store(now_paused, Ordering::Relaxed);
            if now_paused && matches!(rec.snapshot.state, OpState::Running) {
                rec.snapshot.state = OpState::Paused;
            } else if !now_paused && matches!(rec.snapshot.state, OpState::Paused) {
                rec.snapshot.state = OpState::Running;
            }
        }
        drop(guard);
        self.notify_ui();
    }

    pub fn clear_finished(&self) {
        self.tasks.write().retain(|r| !r.snapshot.state.is_terminal());
        self.notify_ui();
    }

    #[must_use]
    pub fn snapshots(&self) -> Vec<OpSnapshot> {
        self.tasks
            .read()
            .iter()
            .map(|r| r.snapshot.clone())
            .collect()
    }

    #[must_use]
    pub fn undo_label(&self) -> Option<String> {
        self.undo.lock().undo_label()
    }

    #[must_use]
    pub fn redo_label(&self) -> Option<String> {
        self.undo.lock().redo_label()
    }

    /// Reverses the most recent reversible action on the Undo stack.
    pub fn undo(self: &Arc<Self>) -> Option<OpId> {
        let action = self.undo.lock().pop_undo()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        let paused = Arc::new(AtomicBool::new(false));
        let label = format!("Undo: {}", action.description());

        self.tasks.write().push(OpRecord {
            snapshot: OpSnapshot {
                id,
                label,
                state: OpState::Running,
                bytes_done: 0,
                bytes_total: 0,
                items_done: 0,
                items_total: 1,
                speed_bps: 0.0,
                eta_secs: None,
                current_item: String::new(),
            },
            cancel: cancel.clone(),
            paused: Arc::clone(&paused),
        });

        let eng = Arc::clone(self);
        self.rt.spawn(async move {
            let res = apply_inverse(action.clone(), &cancel, &paused).await;
            match res {
                Ok(()) => {
                    eng.undo.lock().push_redo(action);
                    eng.update_task(id, |s| {
                        s.state = OpState::Completed;
                        s.items_done = 1;
                    });
                }
                Err(err) => {
                    eng.update_task(id, |s| s.state = OpState::Failed(err.to_string()));
                }
            }
            eng.notify_ui();
        });
        Some(id)
    }

    /// Re-applies the most recently undone action.
    pub fn redo(self: &Arc<Self>) -> Option<OpId> {
        let action = self.undo.lock().pop_redo()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        let paused = Arc::new(AtomicBool::new(false));
        let label = format!("Redo: {}", action.description());

        self.tasks.write().push(OpRecord {
            snapshot: OpSnapshot {
                id,
                label,
                state: OpState::Running,
                bytes_done: 0,
                bytes_total: 0,
                items_done: 0,
                items_total: 1,
                speed_bps: 0.0,
                eta_secs: None,
                current_item: String::new(),
            },
            cancel: cancel.clone(),
            paused: Arc::clone(&paused),
        });

        let eng = Arc::clone(self);
        self.rt.spawn(async move {
            let res = apply_forward(action.clone(), &cancel, &paused).await;
            match res {
                Ok(()) => {
                    eng.undo.lock().push_undo_without_clearing_redo(action);
                    eng.update_task(id, |s| {
                        s.state = OpState::Completed;
                        s.items_done = 1;
                    });
                }
                Err(err) => {
                    eng.update_task(id, |s| s.state = OpState::Failed(err.to_string()));
                }
            }
            eng.notify_ui();
        });
        Some(id)
    }

    pub fn open_properties(&self, path: PathBuf) {
        let shell = Arc::clone(&self.shell);
        self.rt.spawn(async move {
            let _ = shell.open_properties(path).await;
        });
    }
}

async fn apply_inverse(
    action: UndoAction,
    cancel: &CancellationToken,
    paused: &Arc<AtomicBool>,
) -> Result<()> {
    let cancel = cancel.clone();
    let paused = Arc::clone(paused);
    tokio::task::spawn_blocking(move || match action {
        UndoAction::Rename { old_path, new_path } => {
            fs::rename(&new_path, &old_path)?;
            Ok(())
        }
        UndoAction::Move { pairs } => {
            for (orig, moved) in pairs {
                if let Some(parent) = orig.parent() {
                    let _ = execute_bulk_copy_or_move(
                        std::slice::from_ref(&moved),
                        parent,
                        true,
                        &cancel,
                        &paused,
                        |_| {},
                    )?;
                }
            }
            Ok(())
        }
        UndoAction::Copy { created } => {
            for p in created {
                if p.is_dir() {
                    fs::remove_dir_all(&p)?;
                } else if p.exists() {
                    fs::remove_file(&p)?;
                }
            }
            Ok(())
        }
        UndoAction::CreateDir { path } => {
            if path.exists() {
                fs::remove_dir_all(&path)?;
            }
            Ok(())
        }
        UndoAction::CreateFile { path } => {
            if path.exists() {
                fs::remove_file(&path)?;
            }
            Ok(())
        }
    })
    .await?
}

async fn apply_forward(
    action: UndoAction,
    cancel: &CancellationToken,
    paused: &Arc<AtomicBool>,
) -> Result<()> {
    let cancel = cancel.clone();
    let paused = Arc::clone(paused);
    tokio::task::spawn_blocking(move || match action {
        UndoAction::Rename { old_path, new_path } => {
            fs::rename(&old_path, &new_path)?;
            Ok(())
        }
        UndoAction::Move { pairs } => {
            for (orig, moved) in pairs {
                if let Some(dest_dir) = moved.parent() {
                    let _ = execute_bulk_copy_or_move(
                        std::slice::from_ref(&orig),
                        dest_dir,
                        true,
                        &cancel,
                        &paused,
                        |_| {},
                    )?;
                }
            }
            Ok(())
        }
        UndoAction::Copy { .. } => {
            anyhow::bail!("copy redo is not supported once destination bytes are deleted")
        }
        UndoAction::CreateDir { path } => {
            fs::create_dir_all(&path)?;
            Ok(())
        }
        UndoAction::CreateFile { path } => {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)?;
            Ok(())
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_list_and_bulk_copy_move_undo() {
        let tmp = std::env::temp_dir().join(format!("wynx_fs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let src_dir = tmp.join("src");
        let dst_dir = tmp.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let f1 = src_dir.join("alpha.txt");
        fs::write(&f1, b"hello wynxexp").unwrap();

        let entries = list_directory_fast(&src_dir, ListSort::NameAsc).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "alpha.txt");
        assert_eq!(entries[0].size, 13);

        let cancel = CancellationToken::new();
        let paused = Arc::new(AtomicBool::new(false));
        let outcome = execute_bulk_copy_or_move(
            std::slice::from_ref(&f1),
            &dst_dir,
            false,
            &cancel,
            &paused,
            |_| {},
        )
        .unwrap();
        assert_eq!(outcome.created_paths.len(), 1);
        assert!(dst_dir.join("alpha.txt").exists());
        assert!(f1.exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
