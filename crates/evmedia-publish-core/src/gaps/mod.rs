//! Upload gap analysis (`courses.json` four-bucket reporting) and missing-lesson export planning.

mod export_plan;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub use export_plan::{plan_export_missing, MissingLesson, UNPUBLISHABLE};

#[derive(Debug, Clone, Deserialize)]
pub struct CoursesDocument {
    pub generated_at: String,
    pub totals: CoursesTotals,
    pub courses: Vec<CourseRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CoursesTotals {
    pub episodes: usize,
    pub both: usize,
    pub r2: usize,
    pub bilibili: usize,
    pub local: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CourseCounts {
    pub local: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CourseRecord {
    pub name: String,
    pub episode_count: usize,
    #[serde(default)]
    pub size_bytes: u64,
    pub r2_prefix: Option<String>,
    #[serde(default)]
    pub bilibili_ids: Vec<String>,
    pub counts: CourseCounts,
    #[serde(default)]
    pub episodes: Vec<EpisodeRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EpisodeRecord {
    pub title: String,
    #[serde(default)]
    pub file_id: Value,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub local: bool,
    pub r2: Option<bool>,
    pub bilibili: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GapCourseRow {
    pub course: String,
    pub target: String,
    pub files: usize,
    pub bytes: u64,
    pub episodes: Vec<EpisodeBrief>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EpisodeBrief {
    pub title: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NeverUploadedRow {
    pub course: String,
    pub episodes: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GapSummary {
    pub generated_at: String,
    pub courses: usize,
    pub episodes: usize,
    pub both: usize,
    pub r2_done: usize,
    pub bili_done: usize,
    pub local_done: usize,
    pub uploadable_r2: Vec<GapCourseRow>,
    pub uploadable_bili: Vec<GapCourseRow>,
    pub needs_export_r2: Vec<GapCourseRow>,
    pub needs_export_bili: Vec<GapCourseRow>,
    pub never_uploaded: Vec<NeverUploadedRow>,
    pub unknown_r2: Vec<String>,
    pub unknown_bili: Vec<String>,
}

pub fn load_courses_document(path: &Path) -> Result<CoursesDocument> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    serde_json::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))
}

fn bucket_rows(
    courses: &[CourseRecord],
    keep: impl Fn(&EpisodeRecord) -> bool,
    target_of: impl Fn(&CourseRecord) -> String,
    limit: usize,
) -> Vec<GapCourseRow> {
    let mut rows = Vec::new();
    for course in courses {
        let picked: Vec<&EpisodeRecord> = course.episodes.iter().filter(|e| keep(e)).collect();
        if picked.is_empty() {
            continue;
        }
        let bytes = picked.iter().map(|e| e.size_bytes).sum();
        let cap = if limit == 0 { picked.len() } else { limit };
        let episodes = picked
            .iter()
            .take(cap)
            .map(|e| EpisodeBrief {
                title: e.title.clone(),
                size_bytes: e.size_bytes,
            })
            .collect();
        rows.push(GapCourseRow {
            course: course.name.clone(),
            target: target_of(course),
            files: picked.len(),
            bytes,
            episodes,
        });
    }
    rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.course.cmp(&b.course)));
    rows
}

/// Classify all courses in `courses.json` into the four operational gap buckets.
pub fn analyze_gaps(doc: &CoursesDocument, episode_limit: usize) -> GapSummary {
    let r2_target = |c: &CourseRecord| c.r2_prefix.clone().unwrap_or_default();
    let bili_target = |c: &CourseRecord| {
        if c.bilibili_ids.is_empty() {
            "(还没有稿件)".to_string()
        } else {
            c.bilibili_ids.join(",")
        }
    };
    let uploadable_r2 = bucket_rows(
        &doc.courses,
        |e| e.local && e.r2 == Some(false),
        r2_target,
        episode_limit,
    );
    let uploadable_bili = bucket_rows(
        &doc.courses,
        |e| e.local && e.bilibili == Some(false),
        bili_target,
        episode_limit,
    );
    let needs_export_r2 = bucket_rows(
        &doc.courses,
        |e| !e.local && e.r2 == Some(false),
        r2_target,
        episode_limit,
    );
    let needs_export_bili = bucket_rows(
        &doc.courses,
        |e| !e.local && e.bilibili == Some(false),
        bili_target,
        episode_limit,
    );
    let mut never_uploaded: Vec<NeverUploadedRow> = doc
        .courses
        .iter()
        .filter(|c| c.counts.local == 0 && c.r2_prefix.is_none() && c.bilibili_ids.is_empty())
        .map(|c| NeverUploadedRow {
            course: c.name.clone(),
            episodes: c.episode_count,
            bytes: c.size_bytes,
        })
        .collect();
    never_uploaded.sort_by_key(|a| std::cmp::Reverse(a.episodes));
    let unknown_r2 = doc
        .courses
        .iter()
        .filter(|c| c.r2_prefix.is_none())
        .map(|c| c.name.clone())
        .collect();
    let unknown_bili = doc
        .courses
        .iter()
        .filter(|c| c.bilibili_ids.is_empty())
        .map(|c| c.name.clone())
        .collect();

    GapSummary {
        generated_at: doc.generated_at.clone(),
        courses: doc.courses.len(),
        episodes: doc.totals.episodes,
        both: doc.totals.both,
        r2_done: doc.totals.r2,
        bili_done: doc.totals.bilibili,
        local_done: doc.totals.local,
        uploadable_r2,
        uploadable_bili,
        needs_export_r2,
        needs_export_bili,
        never_uploaded,
        unknown_r2,
        unknown_bili,
    }
}

pub fn render_gaps_markdown(s: &GapSummary) -> String {
    let mut lines = vec![
        "# 尚未上传的课程与原因".to_string(),
        String::new(),
        format!(
            "数据来自 `courses.json`（生成于 {}）。共 {} 门课 / {} 集。",
            s.generated_at, s.courses, s.episodes
        ),
        String::new(),
        "> **流水线恢复命令**：`evmedia-publish watch --loop-minutes 20`（幂等重跑）。".to_string(),
        String::new(),
        "## 现状一览".to_string(),
        String::new(),
        format!(
            "* 集数：**{}**，双平台都有 **{}**；R2 有 **{}**，B站 有 **{}**，本地留存 **{}**。",
            s.episodes, s.both, s.r2_done, s.bili_done, s.local_done
        ),
        format!(
            "* 可直接上传：R2 **{}** 个、B站 **{}** 个；需先导出：**{}** 个。",
            s.uploadable_r2.iter().map(|r| r.files).sum::<usize>(),
            s.uploadable_bili.iter().map(|r| r.files).sum::<usize>(),
            s.needs_export_r2.iter().map(|r| r.files).sum::<usize>()
        ),
        format!(
            "* 从未导出过的课：**{} 门 / {} 集**。",
            s.never_uploaded.len(),
            s.never_uploaded.iter().map(|r| r.episodes).sum::<usize>()
        ),
    ];

    let append_table = |out: &mut Vec<String>, heading: &str, rows: &[GapCourseRow]| {
        out.push(String::new());
        out.push(format!("### {heading}"));
        out.push(String::new());
        if rows.is_empty() {
            out.push("（无）".to_string());
            return;
        }
        out.push("| 课程 | 文件数 | 源大小 | 目标 |".to_string());
        out.push("| --- | ---: | ---: | --- |".to_string());
        for r in rows {
            out.push(format!(
                "| {} | {} | {:.2} GB | `{}` |",
                r.course,
                r.files,
                r.bytes as f64 / 1_073_741_824.0,
                r.target
            ));
        }
    };

    append_table(&mut lines, "可直接上传 · R2", &s.uploadable_r2);
    append_table(&mut lines, "可直接上传 · Bilibili", &s.uploadable_bili);
    append_table(&mut lines, "需先导出 · 缺在 R2", &s.needs_export_r2);
    append_table(&mut lines, "需先导出 · 缺在 Bilibili", &s.needs_export_bili);
    lines.push(String::new());
    lines.join("\n")
}
