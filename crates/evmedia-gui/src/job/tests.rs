use super::*;

fn entry(status: JobStatus) -> JobEntry {
    JobEntry::new(
        JobItem {
            id: "1:2".into(),
            course: 1,
            file: 2,
            title: "t".into(),
            duration_seconds: None,
            path: Vec::new(),
            output: PathBuf::from("o.mp4"),
            work: PathBuf::from("w"),
        },
        vec!["export-evs".into()],
        status,
        String::new(),
    )
}

#[test]
fn the_log_keeps_its_tail_rather_than_growing_without_bound() {
    let mut job = entry(JobStatus::Running);
    for index in 0..(MAX_LOG_LINES + 50) {
        job.push_log(&format!("line {index}"));
    }
    assert_eq!(job.log.len(), MAX_LOG_LINES);
    assert!(job
        .log
        .last()
        .unwrap()
        .ends_with(&format!("{}", MAX_LOG_LINES + 49)));
}

/// A skipped row has to say why: "nothing happened" and "this was already done" look the same
/// on screen otherwise, and one of them is a reason to check the output directory.
#[test]
fn a_skipped_row_explains_itself() {
    assert!(entry(JobStatus::Skipped).summary().contains("已跳过"));
}
