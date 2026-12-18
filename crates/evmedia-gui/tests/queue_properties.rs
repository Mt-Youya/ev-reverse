//! Property-based tests for `evmedia-gui` queue state machine invariants
//! (derived from historical fixes `e444ba8` and `8ff2eb0`).

use evmedia_gui::{
    job::{JobEntry, JobStatus, Progress},
    plan::JobItem,
    protocol::Sink,
    queue::Queue,
};
use std::{path::PathBuf, sync::Arc};

struct NullSink;
impl Sink for NullSink {
    fn entry(&self, _entry: &JobEntry) {}
    fn log(&self, _id: &str, _line: &str) {}
}

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn status(&mut self) -> JobStatus {
        match self.next_u64() % 6 {
            0 => JobStatus::Queued,
            1 => JobStatus::Running,
            2 => JobStatus::Complete,
            3 => JobStatus::Skipped,
            4 => JobStatus::Failed,
            _ => JobStatus::Cancelled,
        }
    }
}

fn make_entry(id: usize, status: JobStatus) -> JobEntry {
    JobEntry {
        item: JobItem {
            id: format!("job-{id}"),
            course: 1,
            file: id as i64,
            title: format!("Lesson {id}"),
            duration_seconds: Some(600.0),
            path: vec!["Course".into()],
            output: PathBuf::from(format!("/tmp/nonexistent-{id}.mp4")),
            work: PathBuf::from(format!("/tmp/work-{id}")),
        },
        argv: Vec::new(),
        status,
        stage: None,
        progress: Progress::default(),
        message: "msg".into(),
        pid: if status == JobStatus::Running {
            Some(42)
        } else {
            None
        },
        log: Vec::new(),
        log_path: None,
    }
}

/// Property (bug e444ba8):
/// 1. `clear_finished()` removes ALL and ONLY `Complete | Skipped`, preserving relative order.
/// 2. `clear_finished()` is idempotent.
/// 3. `clear_finished()` followed by `retry_finished()` requeues EVERY `Failed` and `Cancelled`
///    row that existed beforehand, returning their exact count.
#[test]
fn prop_clear_finished_preserves_retryable_work() {
    let mut rng = Rng(0xe444_ba80);
    for _ in 0..200 {
        let n = (rng.next_u64() % 25) as usize;
        let rows: Vec<JobEntry> = (0..n).map(|i| make_entry(i, rng.status())).collect();

        let expected_kept: Vec<String> = rows
            .iter()
            .filter(|e| !matches!(e.status, JobStatus::Complete | JobStatus::Skipped))
            .map(|e| e.item.id.clone())
            .collect();
        let expected_retryable = rows
            .iter()
            .filter(|e| matches!(e.status, JobStatus::Failed | JobStatus::Cancelled))
            .count();

        let queue = Queue::new(Arc::new(NullSink));
        queue.set_rows(rows);

        queue.clear_finished();
        let snap1 = queue.snapshot();
        let actual_kept: Vec<String> = snap1.items.iter().map(|e| e.item.id.clone()).collect();
        assert_eq!(actual_kept, expected_kept);
        assert!(snap1
            .items
            .iter()
            .all(|e| !matches!(e.status, JobStatus::Complete | JobStatus::Skipped)));

        // Idempotency
        queue.clear_finished();
        let snap2 = queue.snapshot();
        assert_eq!(snap2.items.len(), snap1.items.len());

        // Retry after clear must recover every Failed & Cancelled row
        let requeued = queue.retry_finished();
        assert_eq!(requeued, expected_retryable);
        let snap3 = queue.snapshot();
        assert!(snap3
            .items
            .iter()
            .all(|e| !matches!(e.status, JobStatus::Failed | JobStatus::Cancelled)));
    }
}

/// Property (bug 8ff2eb0): `finish(id)` turns any `Running` row without a reported verdict into
/// `Failed` and clears `pid`, and never mutates the status of non-`Running` rows.
#[test]
fn prop_finish_only_fails_unreported_running_rows() {
    let mut rng = Rng(0x8ff2_eb00);
    for _ in 0..100 {
        let rows: Vec<JobEntry> = (0..12).map(|i| make_entry(i, rng.status())).collect();
        let before: Vec<(String, JobStatus)> =
            rows.iter().map(|e| (e.item.id.clone(), e.status)).collect();

        let queue = Queue::new(Arc::new(NullSink));
        queue.set_rows(rows);

        for (id, prev) in &before {
            queue.finish(id);
            let snap = queue.snapshot();
            let entry = snap.items.iter().find(|e| &e.item.id == id).unwrap();
            assert_eq!(entry.pid, None);
            if *prev == JobStatus::Running {
                assert_eq!(entry.status, JobStatus::Failed);
            } else {
                assert_eq!(entry.status, *prev);
            }
        }
    }
}
