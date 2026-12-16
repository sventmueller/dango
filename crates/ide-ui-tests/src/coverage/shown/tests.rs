use std::time::Duration;

use super::*;

fn report(text: &str) -> Coverage {
    ide_test::coverage::lcov(text, Path::new("/p"))
}

fn started() -> (Shown, SystemTime) {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let mut shown = Shown::default();
    shown.start(now);
    shown.took(&report("SF:src/a.rs\nDA:1,1\nDA:2,0\nend_of_record\n"));
    (shown, now)
}

#[test]
fn a_file_unchanged_since_the_run_shows_its_marks_until_its_text_changes() {
    let (mut shown, now) = started();
    let path = Path::new("/p/src/a.rs");
    let first = Revision::new(4);
    let (lines, stale, turned) = shown
        .lines_of(path, first, false, || Some(now))
        .expect("the file's lines");
    assert_eq!(
        (lines.at(1), lines.at(2), stale, turned),
        (Some(true), Some(false), false, false)
    );
    let (_, stale, _) = shown.lines_of(path, first, false, || panic!("asked once")).unwrap();
    assert!(!stale);
    let (_, stale, turned) = shown.lines_of(path, Revision::new(5), true, || None).unwrap();
    assert!(
        stale && turned,
        "an edit turns the marks grey, the whole column at once"
    );
    let (_, stale, turned) = shown.lines_of(path, Revision::new(5), true, || None).unwrap();
    assert!(stale && !turned);
    assert!(
        shown
            .lines_of(Path::new("/p/src/b.rs"), first, false, || None)
            .is_none()
    );
}

#[test]
fn a_file_written_after_the_run_began_or_unsaved_is_stale_from_the_start() {
    let (mut shown, now) = started();
    let path = Path::new("/p/src/a.rs");
    let later = now + Duration::from_secs(1);
    assert!(shown.lines_of(path, Revision::FIRST, false, || Some(later)).unwrap().1);
    let (mut shown, _) = started();
    assert!(shown.lines_of(path, Revision::FIRST, true, || None).unwrap().1);
}

#[test]
fn hidden_coverage_shows_neither_marks_nor_rows() {
    let (mut shown, _) = started();
    assert_eq!(shown.rows(Path::new("/p")).len(), 1);
    shown.hidden = true;
    assert!(
        shown
            .lines_of(Path::new("/p/src/a.rs"), Revision::FIRST, false, || None)
            .is_none()
    );
    assert!(shown.rows(Path::new("/p")).is_empty());
    assert!(!shown.is_empty(), "hiding keeps the report");
}

#[test]
fn reports_of_several_tools_merge_and_a_new_start_forgets_them() {
    let (mut shown, now) = started();
    shown.took(&report(
        "SF:src/a.rs\nDA:2,3\nend_of_record\nSF:/elsewhere/b.go\nDA:1,0\nend_of_record\n",
    ));
    let rows = shown.rows(Path::new("/p"));
    let labels: Vec<(&str, f64)> = rows.iter().map(|r| (r.label.as_str(), r.percent)).collect();
    assert_eq!(labels, [("/elsewhere/b.go", 0.0), ("src/a.rs", 100.0)]);
    shown.start(now);
    assert!(shown.is_empty());
}

#[test]
fn only_a_run_with_coverage_has_a_report_to_read_and_only_once() {
    let mut shown = Shown::default();
    shown.wait_for(Pending {
        key: 3,
        tool: Tool::Go,
        folder: "/p".into(),
        report: "/tmp/scratch/coverage/go.out".into(),
        format: Format::Go { module: None },
        there: false,
    });
    shown.note("cargo test needs cargo-llvm-cov".into());
    assert!(shown.ended(2).is_none());
    assert!(shown.notes_if_done().is_empty(), "the notes wait for the last report");
    assert_eq!(shown.ended(3).map(|p| p.tool), Some(Tool::Go));
    assert!(shown.ended(3).is_none());
    assert!(shown.notes_if_done().is_empty(), "and for its report to be read");
    shown.read();
    assert_eq!(shown.notes_if_done(), ["cargo test needs cargo-llvm-cov"]);
    assert!(shown.notes_if_done().is_empty(), "said once");
}

#[test]
fn a_run_that_never_started_is_not_waited_for_and_a_new_start_counts_on() {
    let (mut shown, now) = started();
    let first = shown.generation();
    shown.wait_for(Pending {
        key: 7,
        tool: Tool::Cargo,
        folder: PathBuf::from("/p"),
        report: PathBuf::from("/tmp/lcov.info"),
        format: Format::Lcov,
        there: false,
    });
    shown.note("cargo needs more".into());
    assert!(shown.notes_if_done().is_empty(), "the run is still awaited");
    shown.not_started(7);
    assert_eq!(shown.notes_if_done(), ["cargo needs more"]);
    shown.start(now);
    assert_ne!(shown.generation(), first, "a report of the runs before is left out");
}

#[test]
fn a_report_from_a_server_is_awaited_until_it_comes_back_not_when_the_run_ends() {
    let mut shown = Shown::default();
    shown.wait_for(Pending {
        key: 4,
        tool: Tool::Cargo,
        folder: "/p".into(),
        report: "/tmp/ide-run-x/coverage/cargo.info".into(),
        format: Format::Lcov,
        there: true,
    });
    assert!(shown.comes_back(4));
    assert!(!shown.comes_back(5));
    assert_eq!(shown.ended(4).map(|p| p.there), Some(true));
    assert!(!shown.comes_back(4), "handed over once");
}
