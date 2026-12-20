//! Missing-lesson planner: publish merged `work/<cid>-<fid>/lesson.ts` or schedule fresh exports.

use super::{load_courses_document, CourseRecord};
use crate::collections::R2_BY_COLLECTION;
use crate::norm::{path_key, strip_media_extensions};
use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Known unpublishable `(course_id, file_id)` pairs (e.g. one truncated AAC frame in 前端工具链).
pub const UNPUBLISHABLE: &[(&str, &str)] = &[("280626", "81102")];

#[derive(Debug, Clone)]
pub struct MissingLesson {
    pub course: String,
    pub course_id: String,
    pub file_id: String,
    pub title: String,
    pub account_id: String,
    pub output: PathBuf,
    pub work: PathBuf,
}

fn value_id_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn safe_mp4_name(title: &str) -> String {
    format!("{}.mp4", strip_media_extensions(title))
}

fn label_categories(node: &Value, root: &str, out: &mut HashMap<String, String>) {
    if let Some(title) = node.get("title").and_then(Value::as_str) {
        out.entry(title.to_string())
            .or_insert_with(|| root.to_string());
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            if child.get("kind").and_then(Value::as_str) != Some("video") {
                label_categories(child, root, out);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_course_detail(
    node: &Value,
    is_root: bool,
    course_name: &str,
    cid: &str,
    account_id: &str,
    collection: &str,
    chapters: &[String],
    out_dir: &Path,
    work_dir: &Path,
    rows: &mut Vec<MissingLesson>,
) {
    let own = node
        .get("self")
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .or_else(|| node.get("title").and_then(Value::as_str));
    let mut here = chapters.to_vec();
    if !is_root {
        if let Some(name) = own {
            if !name.is_empty() {
                here.push(name.to_string());
            }
        }
    }
    if let Some(files) = node.get("files").and_then(Value::as_array) {
        for f in files {
            if f.get("type").and_then(Value::as_str) != Some("video") {
                continue;
            }
            let fid = value_id_string(f.get("file_id").unwrap_or(&Value::Null));
            let raw_title = f.get("title").and_then(Value::as_str).unwrap_or("");
            let mut target = out_dir.join(collection);
            for ch in &here {
                target = target.join(ch);
            }
            target = target.join(safe_mp4_name(raw_title));
            rows.push(MissingLesson {
                course: course_name.to_string(),
                course_id: cid.to_string(),
                file_id: fid.clone(),
                title: raw_title.trim_end_matches(".mp4").to_string(),
                account_id: account_id.to_string(),
                output: target,
                work: work_dir.join(format!("{cid}-{fid}")),
            });
        }
    }
    if let Some(childs) = node.get("childs").and_then(Value::as_array) {
        for child in childs {
            walk_course_detail(
                child,
                false,
                course_name,
                cid,
                account_id,
                collection,
                &here,
                out_dir,
                work_dir,
                rows,
            );
        }
    }
}

/// Plan lessons to either publish from merged `work/<cid>-<fid>/lesson.ts` (`from_cache == true`)
/// or download from scratch (`from_cache == false`).
#[allow(clippy::too_many_arguments)]
pub fn plan_export_missing(
    index_path: &Path,
    catalog_path: &Path,
    courses_path: &Path,
    out_dir: &Path,
    work_dir: &Path,
    from_cache: bool,
    only: &[String],
    smallest_first: bool,
    limit: usize,
) -> Result<Vec<MissingLesson>> {
    let index: Value = serde_json::from_str(&std::fs::read_to_string(index_path)?)?;
    let catalog: Value = serde_json::from_str(&std::fs::read_to_string(catalog_path)?)?;
    let account_id = value_id_string(index.get("account_id").unwrap_or(&Value::Null));

    let mut categories = HashMap::new();
    if let Some(roots) = catalog.get("roots").and_then(Value::as_array) {
        for root in roots {
            let root_title = root.get("title").and_then(Value::as_str).unwrap_or("");
            label_categories(root, root_title, &mut categories);
        }
    }

    let mut all_rows = Vec::new();
    if let Some(courses_obj) = index.get("courses").and_then(Value::as_object) {
        for (cid, record) in courses_obj {
            let Some(detail) = record.get("course_detail") else {
                continue;
            };
            let name = detail
                .get("self")
                .and_then(|s| s.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let mapped = R2_BY_COLLECTION
                .iter()
                .find(|(rel, _)| rel.rsplit('/').next() == Some(path_key(name).as_str()))
                .map(|(rel, _)| (*rel).to_string());
            let collection = match mapped {
                Some(c) => c,
                None => match categories.get(name) {
                    Some(cat) => format!("{cat}/{name}"),
                    None => continue,
                },
            };
            walk_course_detail(
                detail,
                true,
                name,
                cid,
                &account_id,
                &collection,
                &[],
                out_dir,
                work_dir,
                &mut all_rows,
            );
        }
    }

    let mut selected: Vec<MissingLesson> = if from_cache {
        all_rows
            .into_iter()
            .filter(|r| {
                !r.output.exists()
                    && r.work.join("lesson.ts").exists()
                    && !UNPUBLISHABLE.contains(&(r.course_id.as_str(), r.file_id.as_str()))
            })
            .collect()
    } else {
        let doc = load_courses_document(courses_path)?;
        let by_name: HashMap<&str, &CourseRecord> =
            doc.courses.iter().map(|c| (c.name.as_str(), c)).collect();
        all_rows
            .into_iter()
            .filter(|r| {
                if r.output.exists()
                    || UNPUBLISHABLE.contains(&(r.course_id.as_str(), r.file_id.as_str()))
                {
                    return false;
                }
                let Some(course) = by_name.get(r.course.as_str()) else {
                    return false;
                };
                let Some(ep) = course
                    .episodes
                    .iter()
                    .find(|e| value_id_string(&e.file_id) == r.file_id)
                else {
                    return false;
                };
                !ep.local && (ep.r2 == Some(false) || ep.bilibili == Some(false))
            })
            .collect()
    };

    if !only.is_empty() {
        selected.retain(|r| only.iter().any(|k| r.course.contains(k.as_str())));
    }
    if smallest_first {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for r in &selected {
            *counts.entry(r.course.clone()).or_insert(0) += 1;
        }
        selected.sort_by(|a, b| {
            counts[&a.course]
                .cmp(&counts[&b.course])
                .then_with(|| a.course.cmp(&b.course))
                .then_with(|| a.file_id.cmp(&b.file_id))
        });
    }
    if limit > 0 {
        selected.truncate(limit);
    }
    Ok(selected)
}
