use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::RwLock;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::runtime::Handle;
use tracing::{info, warn};
use wynx_core::{FileMatch, IpcRequest, IpcResponse, PIPE_NAME, SearchQuery, read_frame, write_frame};
use wynx_indexer::IndexerEngine;
use wynx_indexer::ntfs::discover_volumes;
use wynx_indexer::search::quick_live_search;

#[derive(Debug, Clone)]
pub struct SearchReply {
    pub query_text: String,
    pub elapsed_ms: f64,
    pub matches: Vec<FileMatch>,
    pub from_service: bool,
}

/// Bridges UI search requests to `wynx-service` over Named Pipes, with non-blocking
/// whole-drive `IndexerEngine` + live scoped directory search fallback.
pub struct SearchBridge {
    rt: Handle,
    fallback_engine: Arc<IndexerEngine>,
    fallback_ready: Arc<AtomicBool>,
    all_drives_ready: Arc<AtomicBool>,
    fallback_started: AtomicBool,
    known_roots: Arc<RwLock<Vec<String>>>,
    latest_seq: Arc<RwLock<u64>>,
}

impl SearchBridge {
    #[must_use]
    pub fn new(rt: Handle) -> Self {
        Self {
            rt,
            fallback_engine: Arc::new(IndexerEngine::new()),
            fallback_ready: Arc::new(AtomicBool::new(false)),
            all_drives_ready: Arc::new(AtomicBool::new(false)),
            fallback_started: AtomicBool::new(false),
            known_roots: Arc::new(RwLock::new(Vec::new())),
            latest_seq: Arc::new(RwLock::new(0)),
        }
    }

    pub fn ensure_fallback_warm(&self) {
        if self.fallback_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let eng = Arc::clone(&self.fallback_engine);
        let ready = Arc::clone(&self.fallback_ready);
        let drives_ready = Arc::clone(&self.all_drives_ready);
        let roots_ref = Arc::clone(&self.known_roots);

        self.rt.spawn_blocking(move || {
            // Seed `%USERPROFILE%` first so user documents/desktop/projects become searchable fast,
            // while mounted drives are indexed cleanly by `sync_volumes`.
            if !drives_ready.load(Ordering::Acquire) {
                if let Ok(user_root) = std::env::var("USERPROFILE") {
                    info!(root = %user_root, "Warming local fallback search index");
                    if let Ok(stats) = eng.index_volume_incremental(&user_root, true) {
                        info!(entries = stats.total_entries, "User profile index ready");
                        ready.store(true, Ordering::Release);
                    }
                }
            }

            // Ensure mounted drives are discovered even if VolumesDiscovered hasn't arrived yet.
            if roots_ref.read().is_empty() {
                if let Ok(vols) = discover_volumes() {
                    let drive_roots: Vec<String> = vols.into_iter().map(|v| v.root).collect();
                    if !drive_roots.is_empty() {
                        *roots_ref.write() = drive_roots.clone();
                        for root in &drive_roots {
                            let _ = eng.index_volume_incremental(root, true);
                        }
                        if let Ok(user_root) = std::env::var("USERPROFILE") {
                            eng.remove_volume(&user_root);
                        }
                        ready.store(true, Ordering::Release);
                        drives_ready.store(true, Ordering::Release);
                    }
                }
            }
        });
    }

    pub fn query_async(
        &self,
        raw_query: String,
        scope_dir: Option<PathBuf>,
        limit: usize,
        on_done: impl FnOnce(SearchReply) + Send + 'static,
    ) {
        let seq = {
            let mut g = self.latest_seq.write();
            *g += 1;
            *g
        };

        let latest_seq = Arc::clone(&self.latest_seq);
        let fallback_engine = Arc::clone(&self.fallback_engine);
        let drives_ready = Arc::clone(&self.all_drives_ready);
        let known_roots = Arc::clone(&self.known_roots);

        self.rt.spawn(async move {
            let q = SearchQuery::parse(&raw_query).with_limit(limit);

            // Try `wynx-service` Named Pipe first (instant when elevated service is running).
            if let Ok(mut client) = ClientOptions::new().open(PIPE_NAME) {
                let t0 = Instant::now();
                if write_frame(&mut client, &IpcRequest::Search(q.clone()))
                    .await
                    .is_ok()
                {
                    if let Ok(Some(IpcResponse::SearchResults {
                        elapsed_us,
                        matches,
                        ..
                    })) = read_frame(&mut client).await
                    {
                        if *latest_seq.read() == seq {
                            on_done(SearchReply {
                                query_text: raw_query,
                                elapsed_ms: (elapsed_us as f64 / 1000.0)
                                    .max(t0.elapsed().as_secs_f64() * 1000.0),
                                matches,
                                from_service: true,
                            });
                        }
                        return;
                    }
                }
            }

            let seq_guard = Arc::clone(&latest_seq);
            let outcome = tokio::task::spawn_blocking(move || {
                let t0 = Instant::now();
                let mut merged: HashMap<String, FileMatch> = HashMap::new();

                // 1. Instant non-blocking search over already-indexed whole-drive / profile entries.
                let idx_out = fallback_engine.search(&q);
                for m in idx_out.matches {
                    let key = m.full_path.to_ascii_lowercase();
                    merged
                        .entry(key)
                        .and_modify(|prev| {
                            if m.score > prev.score {
                                *prev = m.clone();
                            }
                        })
                        .or_insert(m);
                }

                // 2. While full drive indexing is still in progress (or in active directory),
                // merge a fast bounded live scan across `scope_dir` and all mounted drives so
                // files outside `C:\Users` also appear immediately.
                let mut live_roots = Vec::new();
                if let Some(dir) = scope_dir.filter(|p| p.exists()) {
                    live_roots.push(dir);
                }
                if !drives_ready.load(Ordering::Acquire) {
                    let roots_snap = known_roots.read().clone();
                    if roots_snap.is_empty() {
                        if let Ok(vols) = discover_volumes() {
                            for v in vols {
                                let p = PathBuf::from(v.root);
                                if p.exists() && !live_roots.iter().any(|r| r == &p) {
                                    live_roots.push(p);
                                }
                            }
                        }
                    } else {
                        for r in roots_snap {
                            let p = PathBuf::from(r);
                            if p.exists() && !live_roots.iter().any(|x| x == &p) {
                                live_roots.push(p);
                            }
                        }
                    }
                }
                if !live_roots.is_empty() && *seq_guard.read() == seq {
                    let live_hits = quick_live_search(
                        &q,
                        &live_roots,
                        4,
                        18_000,
                        85,
                        &|| *seq_guard.read() != seq,
                    );
                    for m in live_hits {
                        let key = m.full_path.to_ascii_lowercase();
                        merged
                            .entry(key)
                            .and_modify(|prev| {
                                if m.score > prev.score {
                                    *prev = m.clone();
                                }
                            })
                            .or_insert(m);
                    }
                }

                let mut matches: Vec<FileMatch> = merged.into_values().collect();
                matches.sort_unstable_by(|a, b| {
                    b.score
                        .cmp(&a.score)
                        .then_with(|| a.name().len().cmp(&b.name().len()))
                });
                if matches.len() > limit {
                    matches.truncate(limit);
                }

                (t0.elapsed().as_secs_f64() * 1000.0, matches)
            })
            .await
            .ok();

            if let Some((elapsed_ms, matches)) = outcome {
                if *latest_seq.read() == seq {
                    on_done(SearchReply {
                        query_text: raw_query,
                        elapsed_ms,
                        matches,
                        from_service: false,
                    });
                }
            }
        });
    }

    pub fn sync_volumes(
        &self,
        added_roots: Vec<String>,
        removed_roots: Vec<String>,
        on_indexed: impl Fn(String, usize) + Send + Sync + 'static,
    ) {
        if added_roots.is_empty() && removed_roots.is_empty() {
            return;
        }
        {
            let mut kr = self.known_roots.write();
            kr.retain(|r| !removed_roots.iter().any(|rem| rem.eq_ignore_ascii_case(r)));
            for r in &added_roots {
                if !kr.iter().any(|k| k.eq_ignore_ascii_case(r)) {
                    kr.push(r.clone());
                }
            }
        }
        let eng = Arc::clone(&self.fallback_engine);
        let ready = Arc::clone(&self.fallback_ready);
        let drives_ready = Arc::clone(&self.all_drives_ready);
        let cb = Arc::new(on_indexed);

        for root in &added_roots {
            if let Some(drive_ch) = root.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                self.rt.spawn(async move {
                    if let Ok(mut client) = ClientOptions::new().open(PIPE_NAME) {
                        let _ = write_frame(
                            &mut client,
                            &IpcRequest::TriggerRescan {
                                drive: Some(drive_ch),
                            },
                        )
                        .await;
                        let _ = read_frame::<_, IpcResponse>(&mut client).await;
                    }
                });
            }
        }

        self.rt.spawn_blocking(move || {
            for root in &removed_roots {
                eng.remove_volume(root);
            }
            for root in &added_roots {
                match eng.index_volume_incremental(root, true) {
                    Ok(stats) => {
                        if root.eq_ignore_ascii_case("C:\\") {
                            if let Ok(user_root) = std::env::var("USERPROFILE") {
                                eng.remove_volume(&user_root);
                            }
                        }
                        ready.store(true, Ordering::Release);
                        cb(root.clone(), stats.total_entries);
                    }
                    Err(err) => {
                        warn!(volume = %root, error = %err, "Failed to scan attached drive");
                    }
                }
            }
            drives_ready.store(true, Ordering::Release);
        });
    }
}
