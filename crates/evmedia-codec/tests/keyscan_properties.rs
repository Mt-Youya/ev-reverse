//! Property-based tests for `evmedia_codec::keyscan` lesson grouping invariants.

use evmedia_codec::keyscan::{group_by_lesson, KeyEntry, Library};
use std::collections::BTreeMap;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
    fn hex32(&mut self) -> String {
        let mut bytes = [0u8; 16];
        for chunk in bytes.as_chunks_mut::<8>().0 {
            chunk.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        hex::encode(bytes)
    }
    fn segment_name(&mut self) -> String {
        let account = 100_000 + self.usize(900_000);
        let h = self.hex32();
        format!(
            "{account}-{}-{}-{}-{}-{}.ts",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        )
    }
}

/// Property: `keyscan::group_by_lesson` isolates lessons sharing identical segment indexes 0..k.
#[test]
fn prop_group_by_lesson_isolates_lessons() {
    let mut rng = Rng::new(0x6100_0001);
    for _ in 0..50 {
        let lessons = 2 + rng.usize(4);
        let per_lesson = 2 + rng.usize(8);
        let mut lib: Library = BTreeMap::new();
        for l in 0..lessons {
            for idx in 0..per_lesson as u32 {
                lib.insert(
                    rng.segment_name(),
                    KeyEntry {
                        key: rng.hex32(),
                        index: Some(idx),
                        lesson: Some(format!("lesson-{l}")),
                    },
                );
            }
        }
        let grouped = group_by_lesson(&lib);
        assert_eq!(grouped.len(), lessons);
        let total: usize = grouped.values().map(|g| g.entries.len()).sum();
        assert_eq!(total, lessons * per_lesson);
        assert!(grouped.values().all(|g| g.placed));
    }
}

/// Property: `group_by_lesson` never silently drops a segment when two entries collide on the
/// same explicit index; instead it marks `placed = false` and preserves every segment.
#[test]
fn prop_group_by_lesson_handles_index_collision_without_drop() {
    let mut lib: Library = BTreeMap::new();
    lib.insert(
        "119354-00000000-0000-0000-0000-000000000001.ts".into(),
        KeyEntry {
            key: "a".repeat(32),
            index: Some(3),
            lesson: Some("L1".into()),
        },
    );
    lib.insert(
        "119354-00000000-0000-0000-0000-000000000002.ts".into(),
        KeyEntry {
            key: "b".repeat(32),
            index: Some(3),
            lesson: Some("L1".into()),
        },
    );
    let grouped = group_by_lesson(&lib);
    let g = &grouped["L1"];
    assert_eq!(g.entries.len(), 2);
    assert!(!g.placed);
}
