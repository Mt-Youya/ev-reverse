//! Collection lookup and resolution over the static mapping tables.

mod tables;
mod tags;

use crate::norm::path_key;

pub use tables::{BILI_BY_COLLECTION, PART_ALIASES, R2_BY_COLLECTION, SUPERSEDED};
pub use tags::{bili_tags, BILI_TAGS, BILI_TID, PROGRESS_COLLECTIONS, WATERMARK_OFF};

/// Resolve a catalog path to its canonical collection key by collapsing adjacent duplicate titles
/// and searching every contiguous segment run longest-first (fixes bug `cf604f3`).
pub fn resolve_collection(path_parts: &[String]) -> Option<&'static str> {
    let mut collapsed: Vec<String> = Vec::with_capacity(path_parts.len());
    for part in path_parts {
        let normalized = path_key(part);
        if collapsed.last().map(String::as_str) != Some(normalized.as_str()) {
            collapsed.push(normalized);
        }
    }
    for len in (1..=collapsed.len()).rev() {
        for start in 0..=(collapsed.len() - len) {
            let candidate = collapsed[start..start + len].join("/");
            if let Some((key, _)) = BILI_BY_COLLECTION
                .iter()
                .find(|(k, _)| *k == candidate.as_str())
            {
                return Some(*key);
            }
        }
    }
    None
}

/// Look up the R2 prefix for a collection key.
pub fn r2_prefix(collection: &str) -> Option<&'static str> {
    R2_BY_COLLECTION
        .iter()
        .find(|(k, _)| *k == collection)
        .map(|(_, prefix)| *prefix)
}

/// Return true if `bv` is superseded and must never receive appended parts.
pub fn is_superseded(bv: &str) -> bool {
    SUPERSEDED.contains(&bv)
}

/// Return all active (non-superseded) Bilibili BV ids for a collection.
pub fn active_bvs(collection: &str) -> Vec<&'static str> {
    BILI_BY_COLLECTION
        .iter()
        .find(|(k, _)| *k == collection)
        .map(|(_, bvs)| {
            bvs.iter()
                .copied()
                .filter(|bv| !is_superseded(bv))
                .collect()
        })
        .unwrap_or_default()
}

/// Look up an optional part-title alias for a local filename in `collection_title`.
pub fn part_alias(collection_title: &str, file_name: &str) -> Option<&'static str> {
    PART_ALIASES
        .iter()
        .find(|(title, _)| *title == collection_title)
        .and_then(|(_, pairs)| pairs.iter().find(|(f, _)| *f == file_name).map(|(_, a)| *a))
}
