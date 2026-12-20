//! Unit tests for Bilibili upload planning, duplicate/orphan auditing, and four-bucket gap reports.

use evmedia_publish_core::bili::{
    build_biliup_args, classify_part_duplicates, find_orphan_candidates, plan_bili_uploads,
    ArchiveEntry, ArchiveInfo, BiliAction,
};
use evmedia_publish_core::collections::{bili_tags, BILI_TAGS, BILI_TID, WATERMARK_OFF};
use evmedia_publish_core::gaps::{
    analyze_gaps, plan_export_missing, render_gaps_markdown, CoursesDocument,
};
use evmedia_publish_core::norm::norm;
use std::collections::{HashMap, HashSet};

#[test]
fn bili_upload_plan_orders_chapters_and_enforces_watermark_and_private_flags() {
    let dir = std::env::temp_dir().join(format!("evmedia_bili_plan_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let coll = dir.join("前端架构课程/前端工具链");
    std::fs::create_dir_all(coll.join("第四章 Babel")).unwrap();
    std::fs::create_dir_all(coll.join("第一章 概述")).unwrap();
    std::fs::create_dir_all(coll.join("第二章 Prettier")).unwrap();
    std::fs::create_dir_all(coll.join("封面")).unwrap();
    std::fs::write(coll.join("第四章 Babel/01. Babel.mp4"), b"video4").unwrap();
    std::fs::write(coll.join("第一章 概述/01. 介绍.mp4"), b"video1").unwrap();
    std::fs::write(coll.join("第二章 Prettier/01. Prettier.mp4"), b"video2").unwrap();
    std::fs::write(coll.join("封面/前端工具链-合集封面-16x9.png"), b"png").unwrap();

    // Case 1: New archive upload
    let empty_index = HashMap::new();
    let plan = plan_bili_uploads(&dir, &["前端工具链".to_string()], &[], &empty_index);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].action, BiliAction::Upload);
    assert!(plan[0].cover.is_some());
    let names: Vec<String> = plan[0]
        .videos
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["01. 介绍.mp4", "01. Prettier.mp4", "01. Babel.mp4"]
    );

    let args = build_biliup_args(&plan[0]);
    assert_eq!(args[0], "upload");
    assert!(args
        .windows(2)
        .any(|w| w == ["--tid", &BILI_TID.to_string()]));
    assert!(args
        .windows(2)
        .any(|w| w == ["--extra-fields", WATERMARK_OFF]));
    assert!(args.windows(2).any(|w| w == ["--is-only-self", "1"]));
    assert!(args.iter().any(|a| a == "--cover"));

    // Case 2: Append only missing episodes
    let mut parts = HashMap::new();
    parts.insert(norm("01. 介绍.mp4"), vec![300.0]);
    let mut existing = HashMap::new();
    existing.insert(
        "前端工具链".to_string(),
        ArchiveInfo {
            bv: "BV1zqhb6bE1W".to_string(),
            parts,
        },
    );
    let append_plan = plan_bili_uploads(&dir, &["前端工具链".to_string()], &[], &existing);
    assert_eq!(append_plan.len(), 1);
    assert_eq!(
        append_plan[0].action,
        BiliAction::Append("BV1zqhb6bE1W".to_string())
    );
    assert_eq!(append_plan[0].videos.len(), 2);
    let append_args = build_biliup_args(&append_plan[0]);
    assert_eq!(append_args[0], "append");
    assert!(append_args
        .windows(2)
        .any(|w| w == ["--vid", "BV1zqhb6bE1W"]));
    assert!(append_args
        .windows(2)
        .any(|w| w == ["--extra-fields", WATERMARK_OFF]));
    assert!(append_args.windows(2).any(|w| w == ["--is-only-self", "1"]));

    assert!(bili_tags("前端架构课程/前端工具链").is_some());
    assert!(BILI_TAGS.len() >= 55);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_audit_separates_bad_appends_from_legitimate_title_collisions() {
    let parts = vec![
        ("06. APIs".to_string(), Some(2729.0)),
        ("06. APIs.mp4".to_string(), Some(1526.0)),
        ("35. [测试体系]单元测试.mp4".to_string(), Some(2281.0)),
        ("35. [测试体系]单元测试.mp4.mp4".to_string(), Some(2281.2)),
        ("01. 介绍".to_string(), Some(600.0)),
    ];
    let report = classify_part_duplicates(&parts);
    assert!(report
        .duplicates
        .contains_key(&norm("35. [测试体系]单元测试")));
    assert!(!report.duplicates.contains_key(&norm("06. APIs")));
    assert!(report.collisions.contains_key(&norm("06. APIs")));
}

#[test]
fn orphan_audit_matches_unmapped_course_by_prefix_and_skips_known_bvs() {
    let unmapped = vec![
        "Python语言核心精讲".to_string(),
        "完全无关的课程".to_string(),
    ];
    let listed = vec![
        ArchiveEntry {
            bv: "BV1KNOWN".to_string(),
            title: "Python语言核心精讲".to_string(),
            status: "已通过".to_string(),
        },
        ArchiveEntry {
            bv: "BV1ORPHAN".to_string(),
            title: "Python语言基础".to_string(),
            status: "已通过".to_string(),
        },
    ];
    let mut known = HashSet::new();
    known.insert("BV1KNOWN".to_string());

    let found = find_orphan_candidates(&unmapped, &listed, &known);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bv, "BV1ORPHAN");
    assert_eq!(found[0].course_name, "Python语言核心精讲");
}

#[test]
fn four_bucket_gap_analysis_and_export_missing_planner() {
    let raw = r#"{
      "generated_at": "2026-12-20 12:00",
      "totals": { "episodes": 4, "both": 1, "r2": 1, "bilibili": 1, "local": 2 },
      "courses": [
        {
          "name": "前端工具链",
          "episode_count": 3,
          "size_bytes": 3000,
          "r2_prefix": "videos/frontend/toolchain/duyi-edu/",
          "bilibili_ids": ["BV1zqhb6bE1W"],
          "counts": { "local": 2 },
          "episodes": [
            { "title": "01. Done", "file_id": 1, "size_bytes": 1000, "local": true, "r2": true, "bilibili": true },
            { "title": "02. Uploadable", "file_id": 2, "size_bytes": 1000, "local": true, "r2": false, "bilibili": false },
            { "title": "03. NeedExport", "file_id": 3, "size_bytes": 1000, "local": false, "r2": false, "bilibili": true }
          ]
        },
        {
          "name": "坚果驾考",
          "episode_count": 1,
          "size_bytes": 500,
          "r2_prefix": null,
          "bilibili_ids": [],
          "counts": { "local": 0 },
          "episodes": [
            { "title": "01. Intro", "file_id": 9, "size_bytes": 500, "local": false, "r2": null, "bilibili": null }
          ]
        }
      ]
    }"#;
    let doc: CoursesDocument = serde_json::from_str(raw).unwrap();
    let summary = analyze_gaps(&doc, 0);
    assert_eq!(summary.uploadable_r2.len(), 1);
    assert_eq!(summary.uploadable_r2[0].files, 1);
    assert_eq!(summary.uploadable_bili.len(), 1);
    assert_eq!(summary.needs_export_r2.len(), 1);
    assert_eq!(summary.needs_export_bili.len(), 0);
    assert_eq!(summary.never_uploaded.len(), 1);
    assert_eq!(summary.never_uploaded[0].course, "坚果驾考");

    let md = render_gaps_markdown(&summary);
    assert!(md.contains("evmedia-publish watch --loop-minutes 20"));
    assert!(md.contains("前端工具链"));

    // Export missing planner: cached vs download + UNPUBLISHABLE exclusion
    let dir = std::env::temp_dir().join(format!("evmedia_gaps_plan_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out_dir = dir.join("out");
    let work_dir = dir.join("work");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(work_dir.join("280626-3")).unwrap();
    std::fs::create_dir_all(work_dir.join("280626-81102")).unwrap();
    std::fs::write(work_dir.join("280626-3/lesson.ts"), b"ts").unwrap();
    std::fs::write(work_dir.join("280626-81102/lesson.ts"), b"ts").unwrap();

    let courses_path = dir.join("courses.json");
    let catalog_path = dir.join("catalog.json");
    let index_path = dir.join("index.json");
    std::fs::write(&courses_path, raw).unwrap();
    std::fs::write(
        &catalog_path,
        r#"{"roots":[{"title":"前端架构课程","children":[]}]}"#,
    )
    .unwrap();
    std::fs::write(
        &index_path,
        r#"{
          "account_id": 119354,
          "courses": {
            "280626": {
              "course_detail": {
                "self": { "name": "前端工具链" },
                "files": [
                  { "type": "video", "file_id": 3, "title": "03. NeedExport.mp4.mp4" },
                  { "type": "video", "file_id": 81102, "title": "01. ESLint介绍.mp4" }
                ],
                "childs": []
              }
            }
          }
        }"#,
    )
    .unwrap();

    let cached = plan_export_missing(
        &index_path,
        &catalog_path,
        &courses_path,
        &out_dir,
        &work_dir,
        true,
        &[],
        true,
        0,
    )
    .unwrap();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].file_id, "3");
    assert!(cached[0].output.ends_with("03. NeedExport.mp4"));

    let downloads = plan_export_missing(
        &index_path,
        &catalog_path,
        &courses_path,
        &out_dir,
        &work_dir,
        false,
        &[],
        true,
        0,
    )
    .unwrap();
    assert_eq!(downloads.len(), 1);
    assert_eq!(downloads[0].file_id, "3");

    let _ = std::fs::remove_dir_all(&dir);
}
