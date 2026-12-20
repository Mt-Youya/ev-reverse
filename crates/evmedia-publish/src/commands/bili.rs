//! Bilibili status, incremental upload/append, duplicate part audit, and orphan archive audit.

use anyhow::{bail, Result};
use evmedia_publish::bili::{
    classify_part_duplicates, execute_bili_plan, find_orphan_candidates, plan_bili_uploads,
    BiliAction, BiliClient,
};
use evmedia_publish::collections::{active_bvs, BILI_BY_COLLECTION, BILI_TAGS};
use evmedia_publish::gaps::load_courses_document;
use evmedia_publish::norm::norm;
use evmedia_publish::verify::collect_local_videos;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub fn bili_status(filter: Option<&str>) -> Result<()> {
    let bili = BiliClient::from_env_or_default();
    for &(coll, _) in BILI_BY_COLLECTION {
        if filter.is_some_and(|sub| !coll.contains(sub)) {
            continue;
        }
        let bvs = active_bvs(coll);
        let mut total_parts = 0usize;
        for bv in &bvs {
            total_parts += bili
                .bili_parts(bv)?
                .values()
                .map(|v| v.len().max(1))
                .sum::<usize>();
        }
        println!("{coll:<46} bvs={bvs:?} parts={total_parts}");
    }
    Ok(())
}

pub fn bili_upload(out_dir: &Path, only: &[String], skip: &[String], apply: bool) -> Result<()> {
    let bili = BiliClient::from_env_or_default();
    let wanted: HashSet<String> = BILI_TAGS
        .iter()
        .filter(|(rel, _)| only.is_empty() || only.iter().any(|k| rel.contains(k.as_str())))
        .filter(|(rel, _)| !skip.iter().any(|k| rel.contains(k.as_str())))
        .map(|(rel, _)| rel.rsplit('/').next().unwrap_or(rel).to_string())
        .collect();
    let index = bili.archive_index(&wanted)?;
    let plan = plan_bili_uploads(out_dir, only, skip, &index);
    let total_gb = plan.iter().map(|i| i.total_bytes).sum::<u64>() as f64 / 1_073_741_824.0;

    for item in &plan {
        let gb = item.total_bytes as f64 / 1_073_741_824.0;
        let target = match &item.action {
            BiliAction::Upload => "new 稿件".to_string(),
            BiliAction::Append(bv) => format!("append to {bv}"),
        };
        println!(
            "{:<34} {:>3} video(s) {:>6.2} GB  {target}  cover={}",
            item.title,
            item.videos.len(),
            gb,
            if item.cover.is_some() { "yes" } else { "NO" }
        );
    }

    if !apply {
        println!(
            "\n{} submission(s), {total_gb:.2} GB -- dry run (pass --apply)",
            plan.len()
        );
        return Ok(());
    }

    let mut failures = 0usize;
    for item in &plan {
        println!(
            "\n=== {:?} {} ({} part(s)) ===",
            item.action,
            item.title,
            item.videos.len()
        );
        let outcome = execute_bili_plan(&bili, item)?;
        for line in &outcome.summary_lines {
            println!("    {line}");
        }
        if outcome.exit_code != 0 {
            failures += 1;
            eprintln!(
                "    FAILED rc={}: {}",
                outcome.exit_code, outcome.stderr_tail
            );
        }
    }
    if failures > 0 {
        bail!("{failures} Bilibili submission(s) failed");
    }
    Ok(())
}

pub fn bili_check_duplicates(out_dir: &Path, courses_path: &Path, only: &[String]) -> Result<()> {
    let bili = BiliClient::from_env_or_default();
    let catalogue: HashMap<String, usize> = load_courses_document(courses_path)
        .ok()
        .map(|doc| {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for c in &doc.courses {
                *counts.entry(c.name.clone()).or_insert(0) += 1;
            }
            doc.courses
                .into_iter()
                .filter(|c| counts.get(&c.name) == Some(&1))
                .map(|c| (c.name, c.episode_count))
                .collect()
        })
        .unwrap_or_default();

    let mut problems = 0usize;
    println!(
        "{:<34}{:>6}{:>5}{:>6}  note",
        "collection", "parts", "cat", "local"
    );
    println!("{}", "-".repeat(96));
    for &(rel, _) in BILI_BY_COLLECTION {
        if !only.is_empty() && !only.iter().any(|k| rel.contains(k.as_str())) {
            continue;
        }
        let active = active_bvs(rel);
        if active.is_empty() {
            continue;
        }
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let local_count = collect_local_videos(&out_dir.join(rel)).len();
        let expected = catalogue.get(name).copied();

        for bv in active {
            let Ok(parts) = bili.bili_raw_parts(bv) else {
                println!(
                    "{name:<34}{:>6}{:>5}{:>6}  {bv}: no data",
                    "?", "-", local_count
                );
                continue;
            };
            let report = classify_part_duplicates(&parts);
            let mut notes = Vec::new();
            if !report.duplicates.is_empty() {
                problems += 1;
                let desc = report
                    .duplicates
                    .iter()
                    .map(|(t, d)| format!("{t}×{}", d.len()))
                    .collect::<Vec<_>>()
                    .join(", ");
                notes.push(format!("DUPLICATE {desc}"));
            }
            if !report.collisions.is_empty() {
                let desc = report
                    .collisions
                    .iter()
                    .map(|(t, d)| format!("{t} {d:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                notes.push(format!("title collision: {desc}"));
            }
            if let Some(exp) = expected {
                if parts.len() < exp && (exp - parts.len()) > local_count {
                    notes.push(format!("SHORT {} lesson(s)", exp - parts.len()));
                }
            }
            println!(
                "{:<34}{:>6}{:>5}{:>6}  {bv} {}",
                name.chars().take(34).collect::<String>(),
                parts.len(),
                expected.map_or("-".to_string(), |e| e.to_string()),
                local_count,
                notes.join("  ")
            );
        }
    }
    if problems > 0 {
        bail!("{problems} collection(s) have unaccounted duplicate parts");
    }
    println!("no unaccounted duplicates");
    Ok(())
}

pub fn bili_find_orphans(courses_path: &Path, cache_path: &Path, check_parts: bool) -> Result<()> {
    let bili = BiliClient::from_env_or_default();
    let doc = load_courses_document(courses_path)?;
    let unmapped: Vec<_> = doc
        .courses
        .iter()
        .filter(|c| c.r2_prefix.is_none() || c.bilibili_ids.is_empty())
        .collect();
    let unmapped_names: Vec<String> = unmapped.iter().map(|c| c.name.clone()).collect();
    let listed = bili.fetch_listing_cached(cache_path, 10, true)?;
    println!(
        "{} 稿件(s) on account; {} unmapped course(s)\n",
        listed.len(),
        unmapped.len()
    );

    let known: HashSet<String> = BILI_BY_COLLECTION
        .iter()
        .flat_map(|(_, bvs)| bvs.iter().map(|s| (*s).to_string()))
        .collect();
    let found = find_orphan_candidates(&unmapped_names, &listed, &known);
    if found.is_empty() {
        println!("no 稿件 outside the table looks like one of those courses");
        return Ok(());
    }
    for cand in found {
        println!(
            "{:<26} {}  {}",
            cand.course_name, cand.bv, cand.archive_title
        );
        if check_parts {
            if let (Some(course), Ok(remote)) = (
                unmapped.iter().find(|c| c.name == cand.course_name),
                bili.bili_parts(&cand.bv),
            ) {
                let local_titles: HashSet<String> =
                    course.episodes.iter().map(|e| norm(&e.title)).collect();
                let shared = local_titles
                    .iter()
                    .filter(|t| remote.contains_key(*t))
                    .count();
                println!(
                    "    {shared} of {} lesson titles are parts of {}",
                    local_titles.len(),
                    cand.bv
                );
            }
        }
    }
    Ok(())
}
