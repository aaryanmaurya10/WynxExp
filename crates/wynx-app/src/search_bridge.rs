use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::RwLock;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::runtime::Handle;
use tracing::{info, warn};
use wynx_core::{FileMatch, IpcRequest, IpcResponse, PIPE_NAME, SearchQuery, read_frame, write_frame};
use wynx_indexer::{IndexerConfig, IndexerEngine};

#[derive(Debug, Clone)]
pub struct SearchReply {
    pub query_text: String,
    pub elapsed_ms: f64,
    pub matches: Vec<FileMatch>,
    pub from_service: bool,
}

/// Bridges UI search requests to `wynx-service` over Named Pipes, with automatic
/// in-process `IndexerEngine` fallback when the background service is not running.
pub struct SearchBridge {
    rt: Handle,
    fallback_engine: Arc<IndexerEngine>,
    fallback_ready: Arc<AtomicBool>,
    fallback_started: AtomicBool,
    latest_seq: Arc<RwLock<u64>>,
}

impl SearchBridge {
    #[must_use]
    pub fn new(rt: Handle) -> Self {
        Self {
            rt,
            fallback_engine: Arc::new(IndexerEngine::new()),
            fallback_ready: Arc::new(AtomicBool::new(false)),
            fallback_started: AtomicBool::new(false),
            latest_seq: Arc::new(RwLock::new(0)),
        }
    }

    pub fn ensure_fallback_warm(&self) {
        if self.fallback_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let eng = Arc::clone(&self.fallback_engine);
        let ready = Arc::clone(&self.fallback_ready);
        self.rt.spawn_blocking(move || {
            let root = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
            info!(root = %root, "Warming local fallback search index");
            let res = if root == "C:\\" {
                eng.index_system(&IndexerConfig {
                    drive_filter: None,
                    fallback_on_access_denied: true,
                    watch_changes: true,
                })
            } else {
                eng.index_volume_incremental(&root, true)
            };
            match res {
                Ok(stats) => {
                    info!(entries = stats.total_entries, "Local fallback index ready");
                    ready.store(true, Ordering::Release);
                }
                Err(err) => warn!(error = %err, "Local fallback index failed"),
            }
        });
    }

    pub fn query_async(
        &self,
        raw_query: String,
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
        let fallback_ready = Arc::clone(&self.fallback_ready);
        let need_fallback = !fallback_ready.load(Ordering::Acquire);

        let rt_clone = self.rt.clone();
        self.rt.spawn(async move {
            let q = SearchQuery::parse(&raw_query).with_limit(limit);

            // Try `wynx-service` Named Pipe first.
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

            if need_fallback && !fallback_ready.load(Ordering::Acquire) {
                // Trigger local warmup if not already started; return empty quickly.
                let eng = Arc::clone(&fallback_engine);
                let ready = Arc::clone(&fallback_ready);
                let _ = rt_clone
                    .spawn_blocking(move || {
                        if !ready.load(Ordering::Acquire) {
                            let root =
                                std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
                            if eng.index_volume_incremental(&root, true).is_ok() {
                                ready.store(true, Ordering::Release);
                            }
                        }
                    })
                    .await;
            }

            let outcome = tokio::task::spawn_blocking(move || fallback_engine.search(&q))
                .await
                .ok();
            if let Some(out) = outcome {
                if *latest_seq.read() == seq {
                    on_done(SearchReply {
                        query_text: raw_query,
                        elapsed_ms: out.elapsed_us as f64 / 1000.0,
                        matches: out.matches,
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
        let eng = Arc::clone(&self.fallback_engine);
        let ready = Arc::clone(&self.fallback_ready);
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
                        ready.store(true, Ordering::Release);
                        cb(root.clone(), stats.total_entries);
                    }
                    Err(err) => {
                        warn!(volume = %root, error = %err, "Failed to scan attached drive");
                    }
                }
            }
        });
    }
}
