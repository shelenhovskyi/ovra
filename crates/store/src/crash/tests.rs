use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ovra_core::services::CrashReports as _;

use super::{CrashFiles, KEEP};

fn at(ms: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(ms)
}

fn start(dir: &std::path::Path, ms: u64) -> CrashFiles {
    CrashFiles::start_at(dir, at(ms), Some("/home/dana".into())).expect("start")
}

#[test]
fn a_run_that_quit_leaves_nothing_to_show() {
    let data = tempfile::tempdir().expect("tempdir");
    let first = start(data.path(), 1_000);
    first.add("== Window error\nboom\n");
    first.quit();
    let next = start(data.path(), 2_000);
    assert_eq!(next.last(), None);
    assert!(!next.safe_start());
}

#[test]
fn a_run_that_did_not_quit_shows_its_report_with_home_as_tilde() {
    let data = tempfile::tempdir().expect("tempdir");
    let first = start(data.path(), 1_000);
    first.settled();
    first.add("== Window error\nat /home/dana/app/main.ts\n");
    let next = start(data.path(), 2_000);
    let report = next.last().expect("report");
    assert_eq!(report.at_ms, 1_000);
    assert!(report.text.starts_with("Ovra "), "{}", report.text);
    assert!(report.text.contains("at ~/app/main.ts"), "{}", report.text);
    assert!(!report.text.contains("/home/dana"), "{}", report.text);
    // It ended after it settled: not a crash while opening.
    assert!(!next.safe_start());
}

#[test]
fn a_run_without_a_report_shows_none() {
    let data = tempfile::tempdir().expect("tempdir");
    let _first = start(data.path(), 1_000);
    assert_eq!(start(data.path(), 2_000).last(), None);
}

#[test]
fn two_ends_in_a_row_while_opening_make_a_safe_start_until_one_settles() {
    let data = tempfile::tempdir().expect("tempdir");
    let _first = start(data.path(), 1_000);
    let second = start(data.path(), 2_000);
    assert!(!second.safe_start());
    let third = start(data.path(), 3_000);
    assert!(third.safe_start());
    third.settled();
    assert!(!start(data.path(), 4_000).safe_start());
}

#[test]
fn only_the_newest_reports_are_kept() {
    let data = tempfile::tempdir().expect("tempdir");
    for run in 1..=12_u64 {
        let files = start(data.path(), run);
        files.add("entry\n");
        files.quit();
    }
    let mut kept: Vec<String> = std::fs::read_dir(data.path().join("crashes"))
        .expect("dir")
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".txt"))
        .collect();
    kept.sort();
    // The twelfth run pruned before it wrote, so ten older ones and its own.
    assert_eq!(kept.len(), KEEP + 1, "{kept:?}");
    assert!(!kept.contains(&"1.txt".to_owned()), "{kept:?}");
}

#[test]
fn a_panic_goes_into_the_report_without_secrets() {
    let data = tempfile::tempdir().expect("tempdir");
    let files = Arc::new(start(data.path(), 1_000));
    files.write_panics();
    let caught = std::thread::Builder::new()
        .name("worker".into())
        .spawn(|| panic!("bad token ghp_abcdefghijklmnopqrstuvwxyz0123456789"))
        .expect("spawn")
        .join();
    assert!(caught.is_err());
    let report = start(data.path(), 2_000).last().expect("report");
    assert!(report.text.contains("== Panic at "), "{}", report.text);
    assert!(
        report.text.contains("on thread 'worker'"),
        "{}",
        report.text
    );
    assert!(report.text.contains("bad token"), "{}", report.text);
    assert!(!report.text.contains("ghp_abcdef"), "{}", report.text);
    // Windows names the file with backslashes.
    assert!(
        report.text.replace('\\', "/").contains("crash/tests.rs"),
        "{}",
        report.text
    );
}

#[test]
fn settling_after_the_person_quit_leaves_nothing_to_show() {
    let data = tempfile::tempdir().expect("tempdir");
    let first = start(data.path(), 1_000);
    first.add("entry\n");
    first.quit();
    first.settled();
    let next = start(data.path(), 2_000);
    assert_eq!(next.last(), None);
    assert!(!next.safe_start());
}

#[test]
fn only_whole_home_folder_names_become_a_tilde() {
    let home = "/home/dan";
    assert_eq!(
        super::without_home(
            "at /home/dan/x.rs and /home/dana/y and \"/home/dan\" /x/home/dan/z /home/dan",
            home
        ),
        "at ~/x.rs and /home/dana/y and \"~\" /x/home/dan/z ~"
    );
}

#[test]
fn a_report_stops_growing_at_its_cap() {
    let data = tempfile::tempdir().expect("tempdir");
    let mut files = start(data.path(), 1_000);
    files.max_file = 200;
    for _ in 0..20 {
        files.add(&"x".repeat(50));
    }
    let size = std::fs::metadata(files.file()).expect("file").len();
    assert!(size < 300, "{size}");
}
