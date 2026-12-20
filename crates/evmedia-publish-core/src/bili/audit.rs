//! Bilibili archive auditing: duplicate part detection and orphan archive matching.

use super::ArchiveEntry;
use crate::norm::norm;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateReport {
    /// Same normalized title AND identical rounded duration -> bad duplicate append.
    pub duplicates: BTreeMap<String, Vec<f64>>,
    /// Same normalized title with different durations -> distinct lessons sharing a title.
    pub collisions: BTreeMap<String, Vec<f64>>,
}

/// Distinguish bad duplicate appends from legitimate same-title lessons across chapters
/// (fixes bug `4ce7410`).
pub fn classify_part_duplicates(parts: &[(String, Option<f64>)]) -> DuplicateReport {
    let mut grouped: HashMap<String, Vec<f64>> = HashMap::new();
    for (title, duration) in parts {
        grouped
            .entry(norm(title))
            .or_default()
            .push(duration.unwrap_or(0.0));
    }
    let mut duplicates = BTreeMap::new();
    let mut collisions = BTreeMap::new();
    for (title, durations) in grouped {
        if durations.len() < 2 {
            continue;
        }
        let distinct_secs: HashSet<i64> = durations.iter().map(|d| d.round() as i64).collect();
        if distinct_secs.len() == 1 {
            duplicates.insert(title, durations);
        } else {
            collisions.insert(title, durations);
        }
    }
    DuplicateReport {
        duplicates,
        collisions,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanCandidate {
    pub course_name: String,
    pub bv: String,
    pub archive_title: String,
}

/// Match unmapped course names against account archives outside `known_bvs`.
///
/// Mirrors `tools/find_orphan_archives.py`: triggers on substring inclusion or character-set
/// Jaccard similarity > 0.7 after `norm()`.
pub fn find_orphan_candidates(
    unmapped_courses: &[String],
    listed: &[ArchiveEntry],
    known_bvs: &HashSet<String>,
) -> Vec<OrphanCandidate> {
    let mut out = Vec::new();
    for course in unmapped_courses {
        let name = norm(course);
        if name.is_empty() {
            continue;
        }
        let name_chars: HashSet<char> = name.chars().collect();
        for entry in listed {
            if known_bvs.contains(&entry.bv) {
                continue;
            }
            let flat = norm(&entry.title);
            if flat.is_empty() {
                continue;
            }
            let flat_chars: HashSet<char> = flat.chars().collect();
            let inter = flat_chars.intersection(&name_chars).count();
            let union = flat_chars.union(&name_chars).count().max(1);
            let jaccard = inter as f64 / union as f64;
            let prefix_len = flat
                .chars()
                .zip(name.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let min_len = flat.chars().count().min(name.chars().count()).max(1);
            let strong_prefix = prefix_len >= 4 && prefix_len * 4 >= min_len * 3;
            if flat.contains(&name) || name.contains(&flat) || jaccard > 0.7 || strong_prefix {
                out.push(OrphanCandidate {
                    course_name: course.clone(),
                    bv: entry.bv.clone(),
                    archive_title: entry.title.clone(),
                });
                break;
            }
        }
    }
    out
}
