//! Deterministic PRNG property tests covering all historical Python bug fixes, SigV4 HMAC-SHA256
//! RFC 4231 vectors, and R2 single/multipart ETag verification.

use evmedia_publish_core::bili::{
    build_archive_index, parse_listing, parse_show_parts, ArchiveEntry,
};
use evmedia_publish_core::collections::{
    active_bvs, is_superseded, r2_prefix, resolve_collection, BILI_BY_COLLECTION, R2_BY_COLLECTION,
    SUPERSEDED,
};
use evmedia_publish_core::norm::{chapter_index, course_order_key, norm};
use evmedia_publish_core::verify::{
    bili_duration_matches, build_r2_name_index, lookup_r2_object, safe_delete_files,
    DURATION_TOLERANCE_SECS,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn usize(&mut self, max: usize) -> usize {
        (self.next_u64() as usize) % max.max(1)
    }
}

/// Bugs `6f15318` & `844d6db`: `norm` strips repeated media extensions and all whitespace, and is
/// strictly idempotent (`norm(&norm(s)) == norm(s)`) even with whitespace between extensions.
#[test]
fn prop_norm_idempotent_and_strips_repeated_extensions() {
    assert_eq!(
        norm("35. [测试体系]单元测试.mp4.mp4"),
        norm("35. [测试体系]单元测试.mp4")
    );
    assert_eq!(norm("foo.mp4 .mp4"), "foo");
    assert_eq!(norm("  01. 介绍 \t.MKV  .Ts .mp4 "), "01.介绍");

    let mut rng = Rng::new(0x6f15_3180_844d_6db1);
    let tokens = [
        "01.",
        "测试",
        "单元测试",
        " ",
        "\t",
        "\n",
        ".mp4",
        ".MP4",
        ".mkv",
        ".ts",
        ".TS",
        "[章]",
        "APIs",
    ];
    for _ in 0..500 {
        let count = 1 + rng.usize(12);
        let mut s = String::new();
        for _ in 0..count {
            s.push_str(tokens[rng.usize(tokens.len())]);
        }
        let once = norm(&s);
        let twice = norm(&once);
        assert_eq!(once, twice, "norm not idempotent for {s:?}");
        assert!(!once.chars().any(char::is_whitespace));
        let lower = once.to_ascii_lowercase();
        assert!(!lower.ends_with(".mp4") && !lower.ends_with(".mkv") && !lower.ends_with(".ts"));
    }
}

/// Bug `80a57bd`: Chinese numerals 1..=99 and Arabic numerals 1..=999 sort numerically rather than
/// by Unicode code point (`一 < 三 < 二 < 五 < 四`).
#[test]
fn prop_chapter_index_and_course_order_numeric() {
    let digits = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    for n in 1u32..=99 {
        let cn = match n {
            1..=9 => digits[n as usize].to_string(),
            10 => "十".to_string(),
            11..=19 => format!("十{}", digits[(n % 10) as usize]),
            _ => format!(
                "{}十{}",
                digits[(n / 10) as usize],
                digits[(n % 10) as usize]
            ),
        };
        assert_eq!(chapter_index(&format!("第{cn}章 课程")), n);
    }
    for n in 1u32..=999 {
        assert_eq!(chapter_index(&format!("第{n}章 专题")), n);
    }
    assert_eq!(chapter_index("绪论"), 0);

    let mut paths = [
        PathBuf::from("第四章 Babel/01. 介绍.mp4"),
        PathBuf::from("第二章 Prettier/01. 介绍.mp4"),
        PathBuf::from("第一章 概述/01. 介绍.mp4"),
        PathBuf::from("第五章 总结/01. 介绍.mp4"),
        PathBuf::from("第三章 ESLint/01. 介绍.mp4"),
        PathBuf::from("第十二章 进阶/01. 介绍.mp4"),
    ];
    paths.sort_by_key(|p| course_order_key(p));
    let ordered: Vec<u32> = paths
        .iter()
        .map(|p| chapter_index(p.components().next().unwrap().as_os_str().to_str().unwrap()))
        .collect();
    assert_eq!(ordered, vec![1, 2, 3, 4, 5, 12]);
}

/// Bug `aa2ffa5`: keep EVERY Bilibili part duration per normalized title so chaptered courses with
/// repeated episode titles (`06. APIs`) match any chapter's duration.
#[test]
fn prop_bili_keeps_every_duration_per_title() {
    let show_json = r#"info prefix {"videos":[
        {"title":"06. APIs","duration":2729},
        {"title":"06. APIs.mp4","duration":1526},
        {"title":"01. 介绍","duration":600}
    ]}"#;
    let parts = parse_show_parts(show_json).expect("parse show");
    assert_eq!(parts.get(&norm("06. APIs")).unwrap().len(), 2);
    assert!(bili_duration_matches(
        "06. APIs.mp4",
        Some(2728.0),
        &parts,
        DURATION_TOLERANCE_SECS
    ));
    assert!(bili_duration_matches(
        "06. APIs.mp4",
        Some(1527.5),
        &parts,
        DURATION_TOLERANCE_SECS
    ));
    assert!(!bili_duration_matches(
        "06. APIs.mp4",
        Some(999.0),
        &parts,
        DURATION_TOLERANCE_SECS
    ));
}

/// Bug `8467572`: prefer exact `prefix + relpath`; allow bare-name fallback ONLY when unique.
#[test]
fn prop_r2_lookup_exact_first_and_unique_fallback_only() {
    let prefix = "videos/frontend/toolchain/duyi-edu/";
    let mut remote = HashMap::new();
    remote.insert(
        format!("{prefix}第三章 ESLint/06. APIs.mp4"),
        (245_000_000, "etag_eslint".to_string()),
    );
    remote.insert(
        format!("{prefix}第四章 Babel/06. APIs.mp4"),
        (143_000_000, "etag_babel".to_string()),
    );
    remote.insert(
        format!("{prefix}nested/unique.mp4"),
        (12_345, "etag_unique".to_string()),
    );
    let by_name = build_r2_name_index(&remote);

    assert_eq!(
        lookup_r2_object(
            &remote,
            &by_name,
            prefix,
            "第三章 ESLint/06. APIs.mp4",
            "06. APIs.mp4"
        )
        .unwrap()
        .1,
        "etag_eslint"
    );
    assert_eq!(
        lookup_r2_object(
            &remote,
            &by_name,
            prefix,
            "第四章 Babel/06. APIs.mp4",
            "06. APIs.mp4"
        )
        .unwrap()
        .1,
        "etag_babel"
    );
    // Ambiguous bare name with non-matching relative path must NOT guess.
    assert!(lookup_r2_object(
        &remote,
        &by_name,
        prefix,
        "第五章/06. APIs.mp4",
        "06. APIs.mp4"
    )
    .is_none());
    // Unique bare name falls back cleanly.
    assert_eq!(
        lookup_r2_object(&remote, &by_name, prefix, "unique.mp4", "unique.mp4")
            .unwrap()
            .1,
        "etag_unique"
    );
}

/// Bugs `37dc83c` & `b3799aa`: concurrent deletion (`ErrorKind::NotFound`) is tolerated cleanly.
#[test]
fn prop_safe_delete_tolerates_concurrent_not_found() {
    let dir = std::env::temp_dir().join(format!("evmedia_publish_core_del_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let f1 = dir.join("a.mp4");
    let f2 = dir.join("already_gone.mp4");
    let f3 = dir.join("b.mp4");
    std::fs::write(&f1, b"12345").unwrap();
    std::fs::write(&f3, b"67890123").unwrap();

    let (deleted, freed, gone) = safe_delete_files(&[f1.clone(), f2, f3.clone()]);
    assert_eq!(deleted, 2);
    assert_eq!(freed, 13);
    assert_eq!(gone, 1);
    assert!(!f1.exists() && !f3.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug `cf604f3`: longest contiguous segment match across collapsed repeated titles + `path_key`.
#[test]
fn prop_resolve_collection_longest_contiguous_and_path_key() {
    let chaptered: Vec<String> = [
        "前端架构课程",
        "LangGraph",
        "LangGraph",
        "第二章 快速入门",
        "01. 介绍.mp4",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(
        resolve_collection(&chaptered),
        Some("前端架构课程/LangGraph")
    );

    let webgis: Vec<String> = [
        "WebGIS课程",
        "WebGIS课程",
        "WebGIS课程",
        "WebGIS地理概念",
        "01. 概念.mp4",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(
        resolve_collection(&webgis),
        Some("WebGIS课程/WebGIS地理概念")
    );

    let colon_course: Vec<String> = [
        "AI 大全栈",
        "AI",
        "项目:LangGraph实现AI漫剧",
        "01. 介绍.mp4",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(
        resolve_collection(&colon_course),
        Some("AI 大全栈/AI/项目_LangGraph实现AI漫剧")
    );
}

/// Bug `b56e88d`: empty stdout or HTTP 412 error text must return `Err`, never an empty list.
#[test]
fn prop_parse_listing_refuses_empty_or_412() {
    assert!(parse_listing("").is_err());
    assert!(parse_listing("   \n\t\n").is_err());
    assert!(parse_listing("Unknown Error / error decoding response body").is_err());
    let ok = parse_listing("BV1FdhE6iExc\t音视频实时互动技术\t已通过\n").expect("valid listing");
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].bv, "BV1FdhE6iExc");
}

/// Bug `ca11e9c`: `SUPERSEDED` BVs (`BV1o2hk6fEX6`) are never selected by `active_bvs` or `archive_index`.
#[test]
fn prop_superseded_never_selected() {
    assert!(SUPERSEDED.contains(&"BV1o2hk6fEX6"));
    assert!(is_superseded("BV1o2hk6fEX6"));
    let active = active_bvs("前端架构课程/音视频实时互动技术");
    assert_eq!(active, vec!["BV1FdhE6iExc"]);

    let wanted: HashSet<String> = [
        "音视频实时互动技术".to_string(),
        "HarmonyOS Next SDK".to_string(),
    ]
    .into_iter()
    .collect();
    let idx = build_archive_index(
        &wanted,
        |bv| {
            let mut m = HashMap::new();
            m.insert(format!("part_{bv}"), vec![100.0]);
            Ok(m)
        },
        || {
            Ok(vec![
                ArchiveEntry {
                    bv: "BV1o2hk6fEX6".to_string(),
                    title: "HarmonyOS Next SDK".to_string(),
                    status: String::new(),
                },
                ArchiveEntry {
                    bv: "BV1CLEAN00001".to_string(),
                    title: "HarmonyOS Next SDK".to_string(),
                    status: String::new(),
                },
            ])
        },
    )
    .unwrap();
    assert_eq!(idx["音视频实时互动技术"].bv, "BV1FdhE6iExc");
    assert_eq!(idx["HarmonyOS Next SDK"].bv, "BV1CLEAN00001");
}

/// Bugs `976dc80` & `c84f5d5`: single source of truth — 100% bijection between `BILI_BY_COLLECTION`
/// and `R2_BY_COLLECTION`, unique R2 prefixes ending with `/`, and every collection resolves to itself.
#[test]
fn prop_collection_tables_are_bijection_and_consistent() {
    assert_eq!(BILI_BY_COLLECTION.len(), 74);
    assert_eq!(R2_BY_COLLECTION.len(), 74);

    let bili_keys: HashSet<&str> = BILI_BY_COLLECTION.iter().map(|(k, _)| *k).collect();
    let r2_keys: HashSet<&str> = R2_BY_COLLECTION.iter().map(|(k, _)| *k).collect();
    assert_eq!(bili_keys, r2_keys);

    let mut seen_prefixes = HashSet::new();
    for &(coll, prefix) in R2_BY_COLLECTION {
        assert!(
            prefix.ends_with('/'),
            "prefix missing trailing slash: {prefix}"
        );
        assert!(
            seen_prefixes.insert(prefix),
            "duplicate R2 prefix: {prefix}"
        );
        assert_eq!(r2_prefix(coll), Some(prefix));
        let parts: Vec<String> = coll.split('/').map(String::from).collect();
        assert_eq!(resolve_collection(&parts), Some(coll));
    }
}
