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
}
