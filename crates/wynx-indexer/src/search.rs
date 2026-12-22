use std::time::Instant;

use memchr::memmem;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as NucleoConfig, Matcher, Utf32Str};
use rayon::prelude::*;
use regex_automata::meta::Regex;
use wynx_core::{EntryTypeFilter, FileMatch, SearchMode, SearchQuery, SortOrder};

use crate::arena::{IndexStore, NodeId, char_presence_mask};

/// Output of a search execution against `IndexStore`.
#[derive(Debug)]
pub struct SearchOutcome {
    pub elapsed_us: u64,
    pub total_candidates: usize,
    pub matches: Vec<FileMatch>,
}

/// Executes a parallel search over `store` returning up to `query.limit` ranked results.
pub fn execute_search(store: &IndexStore, query: &SearchQuery) -> SearchOutcome {
    let start = Instant::now();
    let total_nodes = store.alive.len();
    if total_nodes == 0 {
        return SearchOutcome {
            elapsed_us: start.elapsed().as_micros() as u64,
            total_candidates: 0,
            matches: Vec::new(),
        };
    }

    // Resolve requested extensions to u16 IDs up front.
    let mut target_exts: Vec<u16> = Vec::with_capacity(query.extensions.len());
    if !query.extensions.is_empty() {
        for ext in &query.extensions {
            if let Some(id) = store.exts.lookup(ext) {
                target_exts.push(id);
            }
        }
        // User asked for specific extensions, none of which exist in the index.
        if target_exts.is_empty() {
            return SearchOutcome {
                elapsed_us: start.elapsed().as_micros() as u64,
                total_candidates: 0,
                matches: Vec::new(),
            };
        }
    }

    let mode = match query.mode {
        SearchMode::Auto => SearchMode::Substring,
        other => other,
    };

    let pattern_str = query.pattern.as_str();
    let mut scored_hits: Vec<(NodeId, u32)> = match mode {
        SearchMode::Regex => search_regex(store, query, &target_exts, pattern_str),
        SearchMode::Fuzzy => search_fuzzy(store, query, &target_exts, pattern_str),
        SearchMode::Substring | SearchMode::Auto => {
            search_substring(store, query, &target_exts, pattern_str)
        }
    };

    let total_candidates = scored_hits.len();

    // Sort before path-materialization when no path filter is active, or sort all if path_filter is set.
    let has_path_filter = query.path_filter.is_some();
    if !has_path_filter {
        sort_scored_hits(store, &mut scored_hits, query.sort);
        if scored_hits.len() > query.limit {
            scored_hits.truncate(query.limit);
        }
    }

    let path_needle = query.path_filter.as_deref();
    let mut matches = Vec::with_capacity(query.limit.min(scored_hits.len()));

    if has_path_filter {
        // Materialize in score order or sort first so we stop as soon as we hit `limit`.
        sort_scored_hits(store, &mut scored_hits, query.sort);
        for (node_id, score) in scored_hits {
            let (full_path, name_start) = store.materialize_path(node_id);
            if let Some(needle) = path_needle {
                if !contains_ascii_ci(&full_path, needle) {
                    continue;
                }
            }
            let idx = node_id as usize;
            matches.push(FileMatch {
                volume_id: store.volume_ids[idx],
                full_path,
                name_start,
                flags: store.flags[idx],
                size: store.sizes[idx],
                modified_unix_ms: store.mtimes_ms[idx],
                score,
            });
            if matches.len() >= query.limit {
                break;
            }
        }
    } else {
        for (node_id, score) in scored_hits {
            let (full_path, name_start) = store.materialize_path(node_id);
            let idx = node_id as usize;
            matches.push(FileMatch {
                volume_id: store.volume_ids[idx],
                full_path,
                name_start,
                flags: store.flags[idx],
                size: store.sizes[idx],
                modified_unix_ms: store.mtimes_ms[idx],
                score,
            });
        }
    }

    SearchOutcome {
        elapsed_us: start.elapsed().as_micros() as u64,
        total_candidates,
        matches,
    }
}

#[inline]
fn passes_metadata_filters(
    store: &IndexStore,
    idx: usize,
    query: &SearchQuery,
    target_exts: &[u16],
) -> bool {
    if store.alive[idx] == 0 {
        return false;
    }
    let flags = store.flags[idx];
    if !query.include_hidden && flags.is_hidden() {
        return false;
    }
    match query.entry_type {
        EntryTypeFilter::All => {}
        EntryTypeFilter::FilesOnly if flags.is_dir() => return false,
        EntryTypeFilter::DirsOnly if !flags.is_dir() => return false,
        _ => {}
    }
    if !target_exts.is_empty() && !target_exts.contains(&store.ext_ids[idx]) {
        return false;
    }
    true
}

fn search_substring(
    store: &IndexStore,
    query: &SearchQuery,
    target_exts: &[u16],
    pattern: &str,
) -> Vec<(NodeId, u32)> {
    // Empty pattern returns metadata-filtered entries (e.g. `ext:rs` or `type:dir`).
    if pattern.is_empty() {
        return (0..store.alive.len())
            .into_par_iter()
            .filter_map(|idx| {
                if passes_metadata_filters(store, idx, query, target_exts) {
                    Some((idx as NodeId, 100))
                } else {
                    None
                }
            })
            .collect();
    }

    let pat_lower = if query.case_sensitive {
        pattern.to_string()
    } else {
        pattern.to_ascii_lowercase()
    };
    let pat_bytes = pat_lower.as_bytes();
    let q_mask = if pattern.is_ascii() {
        char_presence_mask(pat_bytes)
    } else {
        0
    };

    // Use trigram index when query is >= 3 ASCII bytes.
    let trigram_candidates = if !query.case_sensitive && pattern.is_ascii() && pat_bytes.len() >= 3
    {
        store.trigrams.query_candidates(pat_bytes)
    } else {
        None
    };

    let eval_node = |idx: usize, finder: &memmem::Finder<'_>| -> Option<(NodeId, u32)> {
        if !passes_metadata_filters(store, idx, query, target_exts) {
            return None;
        }
        if q_mask != 0 && (store.char_masks[idx] & q_mask) != q_mask {
            return None;
        }
        let start = store.name_offsets[idx] as usize;
        let len = store.name_lens[idx] as usize;
        let name_bytes = &store.name_arena[start..start + len];

        let pos = if query.case_sensitive {
            finder.find(name_bytes)?
        } else if name_bytes.is_ascii() {
            let mut stack_buf = [0u8; 512];
            if name_bytes.len() <= stack_buf.len() {
                for (dst, &src) in stack_buf.iter_mut().zip(name_bytes) {
                    *dst = src.to_ascii_lowercase();
                }
                finder.find(&stack_buf[..name_bytes.len()])?
            } else {
                let lowered = name_bytes.to_ascii_lowercase();
                finder.find(&lowered)?
            }
        } else {
            let name_str = std::str::from_utf8(name_bytes).ok()?;
            let lowered = name_str.to_lowercase();
            lowered.find(&pat_lower)?
        };

        let score = score_substring_match(name_bytes.len(), pat_bytes.len(), pos);
        Some((idx as NodeId, score))
    };

    if let Some(candidates) = trigram_candidates {
        candidates
            .par_chunks(2048)
            .map_init(
                || memmem::Finder::new(pat_bytes),
                |finder, chunk| {
                    let mut local = Vec::new();
                    for &node_id in chunk {
                        if let Some(hit) = eval_node(node_id as usize, finder) {
                            local.push(hit);
                        }
                    }
                    local
                },
            )
            .flatten()
            .collect()
    } else {
        (0..store.alive.len())
            .into_par_iter()
            .chunks(4096)
            .map_init(
                || memmem::Finder::new(pat_bytes),
                |finder, chunk| {
                    let mut local = Vec::new();
                    for idx in chunk {
                        if let Some(hit) = eval_node(idx, finder) {
                            local.push(hit);
                        }
                    }
                    local
                },
            )
            .flatten()
            .collect()
    }
}

fn search_fuzzy(
    store: &IndexStore,
    query: &SearchQuery,
    target_exts: &[u16],
    pattern: &str,
) -> Vec<(NodeId, u32)> {
    if pattern.is_empty() {
        return search_substring(store, query, target_exts, "");
    }

    let case_matching = if query.case_sensitive {
        CaseMatching::Respect
    } else {
        CaseMatching::Ignore
    };
    let parsed_pat = Pattern::new(
        pattern,
        case_matching,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let q_mask = if pattern.is_ascii() {
        char_presence_mask(pattern.as_bytes())
    } else {
        0
    };

    (0..store.alive.len())
        .into_par_iter()
        .chunks(4096)
        .map_init(
            || (Matcher::new(NucleoConfig::DEFAULT.match_paths()), Vec::<char>::with_capacity(256)),
            |(matcher, utf32_buf), chunk| {
                let mut local = Vec::new();
                for idx in chunk {
                    if !passes_metadata_filters(store, idx, query, target_exts) {
                        continue;
                    }
                    if q_mask != 0 && (store.char_masks[idx] & q_mask) != q_mask {
                        continue;
                    }
                    let start = store.name_offsets[idx] as usize;
                    let len = store.name_lens[idx] as usize;
                    let Ok(name) = std::str::from_utf8(&store.name_arena[start..start + len]) else {
                        continue;
                    };
                    utf32_buf.clear();
                    let haystack = Utf32Str::new(name, utf32_buf);
                    if let Some(score) = parsed_pat.score(haystack, matcher) {
                        local.push((idx as NodeId, score));
                    }
                }
                local
            },
        )
        .flatten()
        .collect()
}

fn search_regex(
    store: &IndexStore,
    query: &SearchQuery,
    target_exts: &[u16],
    pattern: &str,
) -> Vec<(NodeId, u32)> {
    if pattern.is_empty() {
        return search_substring(store, query, target_exts, "");
    }

    let Ok(re) = Regex::builder()
        .syntax(regex_automata::util::syntax::Config::new().case_insensitive(!query.case_sensitive))
        .build(pattern)
    else {
        return Vec::new();
    };

    (0..store.alive.len())
        .into_par_iter()
        .chunks(4096)
        .map(|chunk| {
            let mut local = Vec::new();
            for idx in chunk {
                if !passes_metadata_filters(store, idx, query, target_exts) {
                    continue;
                }
                let start = store.name_offsets[idx] as usize;
                let len = store.name_lens[idx] as usize;
                let name_bytes = &store.name_arena[start..start + len];
                if let Some(m) = re.find(name_bytes) {
                    let score = score_substring_match(name_bytes.len(), m.len(), m.start());
                    local.push((idx as NodeId, score));
                }
            }
            local
        })
        .flatten()
        .collect()
}

#[inline]
fn score_substring_match(name_len: usize, pat_len: usize, match_pos: usize) -> u32 {
    if name_len == pat_len && match_pos == 0 {
        return 10_000;
    }
    let mut score = 2_000u32;
    if match_pos == 0 {
        score += 1_500;
    } else {
        score = score.saturating_sub((match_pos as u32).min(500) * 2);
    }
    // Shorter names rank slightly higher when match position ties.
    score.saturating_sub((name_len.saturating_sub(pat_len) as u32).min(500))
}

fn sort_scored_hits(store: &IndexStore, hits: &mut [(NodeId, u32)], sort: SortOrder) {
    match sort {
        SortOrder::Relevance => {
            hits.par_sort_unstable_by(|a, b| {
                b.1.cmp(&a.1).then_with(|| {
                    store.name_lens[a.0 as usize].cmp(&store.name_lens[b.0 as usize])
                })
            });
        }
        SortOrder::NameAsc => {
            hits.par_sort_unstable_by(|a, b| store.name_str(a.0).cmp(store.name_str(b.0)));
        }
        SortOrder::SizeDesc => {
            hits.par_sort_unstable_by(|a, b| {
                store.sizes[b.0 as usize]
                    .cmp(&store.sizes[a.0 as usize])
                    .then_with(|| b.1.cmp(&a.1))
            });
        }
        SortOrder::ModifiedDesc => {
            hits.par_sort_unstable_by(|a, b| {
                store.mtimes_ms[b.0 as usize]
                    .cmp(&store.mtimes_ms[a.0 as usize])
                    .then_with(|| b.1.cmp(&a.1))
            });
        }
    }
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle_lower)
}

/// Performs an immediate bounded live filesystem search across `roots` so results appear in
/// milliseconds even before background volume indexing finishes.
pub fn quick_live_search(
    query: &SearchQuery,
    roots: &[std::path::PathBuf],
    max_depth: usize,
    max_entries: usize,
    max_ms: u64,
    should_abort: &(dyn Fn() -> bool + Send + Sync),
) -> Vec<FileMatch> {
    use jwalk::WalkDir;
    use std::time::{Duration, UNIX_EPOCH};
    use wynx_core::FileFlags;

    if roots.is_empty() {
        return Vec::new();
    }

    let start = Instant::now();
    let deadline = Duration::from_millis(max_ms);
    let pat = query.pattern.as_str();
    let pat_lower = if query.case_sensitive {
        pat.to_string()
    } else {
        pat.to_ascii_lowercase()
    };
    let pat_bytes = pat_lower.as_bytes();
    let finder = if query.mode == SearchMode::Substring || query.mode == SearchMode::Auto {
        if pat.is_empty() {
            None
        } else {
            Some(memmem::Finder::new(pat_bytes))
        }
    } else {
        None
    };
    let compiled_regex = if query.mode == SearchMode::Regex {
        Regex::builder()
            .syntax(regex_automata::util::syntax::Config::new().case_insensitive(!query.case_sensitive))
            .build(pat)
            .ok()
    } else {
        None
    };
    let fuzzy_pat = if query.mode == SearchMode::Fuzzy && !pat.is_empty() {
        let cm = if query.case_sensitive {
            CaseMatching::Respect
        } else {
            CaseMatching::Ignore
        };
        Some(Pattern::new(pat, cm, Normalization::Smart, AtomKind::Fuzzy))
    } else {
        None
    };
    let mut matcher = Matcher::new(NucleoConfig::DEFAULT.match_paths());
    let mut utf32_buf: Vec<char> = Vec::with_capacity(128);
    let path_needle = query.path_filter.as_deref();
    let mut hits: Vec<FileMatch> = Vec::new();
    let mut visited = 0usize;

    for root in roots {
        if !root.exists() || should_abort() || start.elapsed() > deadline {
            break;
        }
        let walker = WalkDir::new(root)
            .max_depth(max_depth)
            .skip_hidden(!query.include_hidden)
            .sort(false)
            .process_read_dir(|_depth, _path, _state, children| {
                children.retain(|res| {
                    let Ok(child) = res else { return false };
                    if child.file_type.is_dir() {
                        let name = child.file_name.to_string_lossy();
                        if name.eq_ignore_ascii_case("WinSxS")
                            || name.eq_ignore_ascii_case("System Volume Information")
                            || name.eq_ignore_ascii_case("$Recycle.Bin")
                            || name.eq_ignore_ascii_case("$WINDOWS.~BT")
                            || name.eq_ignore_ascii_case("SoftwareDistribution")
                        {
                            return false;
                        }
                    }
                    true
                });
            });

        for entry_res in walker {
            if visited.is_multiple_of(256) && (should_abort() || start.elapsed() > deadline) {
                break;
            }
            let Ok(entry) = entry_res else {
                continue;
            };
            if entry.depth == 0 {
                continue;
            }
            visited += 1;
            if visited > max_entries {
                break;
            }

            let is_dir = entry.file_type.is_dir();
            match query.entry_type {
                EntryTypeFilter::FilesOnly if is_dir => continue,
                EntryTypeFilter::DirsOnly if !is_dir => continue,
                _ => {}
            }

            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };

            if !query.extensions.is_empty() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if !query.extensions.iter().any(|wanted| wanted == &ext) {
                    continue;
                }
            }

            let score = match query.mode {
                SearchMode::Regex => {
                    let Some(re) = &compiled_regex else { continue };
                    if !re.is_match(name.as_bytes()) {
                        continue;
                    }
                    500u32.saturating_sub((name.len() as u32).min(400))
                }
                SearchMode::Fuzzy => {
                    if let Some(fp) = &fuzzy_pat {
                        utf32_buf.clear();
                        let hay = Utf32Str::new(name, &mut utf32_buf);
                        let Some(sc) = fp.score(hay, &mut matcher) else {
                            continue;
                        };
                        sc
                    } else {
                        100
                    }
                }
                SearchMode::Substring | SearchMode::Auto => {
                    if pat.is_empty() {
                        100
                    } else {
                        let Some(fnd) = &finder else { continue };
                        let pos = if query.case_sensitive {
                            let Some(p) = fnd.find(name.as_bytes()) else { continue };
                            p
                        } else if name.is_ascii() {
                            let lower = name.to_ascii_lowercase();
                            let Some(p) = fnd.find(lower.as_bytes()) else { continue };
                            p
                        } else {
                            let lower = name.to_lowercase();
                            let Some(p) = lower.find(&pat_lower) else { continue };
                            p
                        };
                        score_substring_match(name.len(), pat_bytes.len(), pos)
                    }
                }
            };

            let full_path = path.to_string_lossy().into_owned();
            if let Some(needle) = path_needle {
                if !contains_ascii_ci(&full_path, needle) {
                    continue;
                }
            }
            let name_start = full_path
                .rfind(['\\', '/'])
                .map_or(0, |i| i + 1)
                .min(full_path.len());

            let (size, mtime_ms) = if let Ok(meta) = entry.metadata() {
                let sz = if is_dir { 0 } else { meta.len() };
                let mt = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                (sz, mt)
            } else {
                (0, 0)
            };

            let mut flag_bits = if is_dir { FileFlags::DIRECTORY } else { 0 };
            if name.starts_with('.') {
                flag_bits |= FileFlags::HIDDEN;
            }

            hits.push(FileMatch {
                volume_id: 0,
                full_path,
                name_start: name_start as u32,
                flags: FileFlags(flag_bits),
                size,
                modified_unix_ms: mtime_ms,
                score,
            });
        }
    }

    hits.sort_unstable_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.name().len().cmp(&b.name().len()))
    });
    if hits.len() > query.limit {
        hits.truncate(query.limit);
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use wynx_core::{FileFlags, VolumeKind};

    fn build_sample_store() -> IndexStore {
        let mut store = IndexStore::new();
        let vol = store.register_volume("C:\\".into(), "System".into(), VolumeKind::Ntfs);
        let root = store.volumes[vol as usize].root_node;
        let proj = store.alloc_node(
            vol,
            10,
            root,
            "Projects",
            FileFlags(FileFlags::DIRECTORY),
            0,
            100,
        );
        let src = store.alloc_node(vol, 11, proj, "src", FileFlags(FileFlags::DIRECTORY), 0, 100);
        store.alloc_node(vol, 12, src, "main.rs", FileFlags(0), 1024, 200);
        store.alloc_node(vol, 13, src, "wynx_indexer.rs", FileFlags(0), 4096, 300);
        store.alloc_node(vol, 14, proj, "Cargo.toml", FileFlags(0), 512, 250);
        store.rebuild_trigrams();
        store
    }

    #[test]
    fn trigram_substring_and_ext_filter() {
        let store = build_sample_store();
        let q = SearchQuery::parse("ext:rs indexer");
        let res = execute_search(&store, &q);
        assert_eq!(res.matches.len(), 1);
        assert_eq!(res.matches[0].full_path, "C:\\Projects\\src\\wynx_indexer.rs");
        assert_eq!(res.matches[0].name(), "wynx_indexer.rs");
    }

    #[test]
    fn fuzzy_and_regex_queries() {
        let store = build_sample_store();

        let fuzzy = SearchQuery::parse("fuzzy:wnxind");
        let res_f = execute_search(&store, &fuzzy);
        assert_eq!(res_f.matches.len(), 1);
        assert_eq!(res_f.matches[0].name(), "wynx_indexer.rs");

        let regex = SearchQuery::parse("regex:^cargo\\..*$");
        let res_r = execute_search(&store, &regex);
        assert_eq!(res_r.matches.len(), 1);
        assert_eq!(res_r.matches[0].name(), "Cargo.toml");
    }

    #[test]
    fn path_prefix_and_usn_updates() {
        let mut store = build_sample_store();
        store.upsert_usn_entry(0, 99, 11, "lib.rs", FileFlags(0));

        let q = SearchQuery::parse("in:Projects\\src lib");
        let res = execute_search(&store, &q);
        assert_eq!(res.matches.len(), 1);
        assert_eq!(res.matches[0].full_path, "C:\\Projects\\src\\lib.rs");

        assert!(store.remove_by_frn(0, 99));
        let res_after = execute_search(&store, &q);
        assert!(res_after.matches.is_empty());
    }

    #[test]
    fn quick_live_search_ranks_exact_and_prefix_top() {
        let dir = std::env::temp_dir().join(format!("wynx_live_search_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("my_call_notes.txt"), b"a").unwrap();
        std::fs::write(dir.join("call"), b"b").unwrap();
        std::fs::write(dir.join("sub").join("callback.rs"), b"c").unwrap();
        std::fs::write(dir.join("unrelated.txt"), b"d").unwrap();

        let q = SearchQuery::parse("call");
        let hits = quick_live_search(&q, &[dir.clone()], 3, 1000, 1000, &|| false);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].name(), "call");
        assert_eq!(hits[1].name(), "callback.rs");
        assert_eq!(hits[2].name(), "my_call_notes.txt");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
