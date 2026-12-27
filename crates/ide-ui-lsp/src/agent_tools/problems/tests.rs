use std::time::{Duration, Instant};

use ide_lsp::uri;

use super::super::tests::{LIB, add_slot, inner, project, starting_server};
use super::*;

fn silence(from: u64, newest: Option<u64>, now: Instant) -> Silence {
    Silence {
        from,
        newest,
        last: now,
        until: now + LIMIT,
    }
}

#[test]
fn a_changed_text_is_checked_after_its_first_list_and_a_quiet_time() {
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let mut wait = silence(5, Some(3), start);
    assert_eq!(
        wait.over(Some(3), false, after(1500)),
        None,
        "the list is of the old text"
    );
    assert_eq!(wait.over(Some(5), false, after(2000)), None);
    assert_eq!(wait.over(Some(6), false, after(2800)), None, "another list came");
    assert_eq!(wait.over(Some(6), true, after(3700)), None, "it checks on");
    assert_eq!(wait.over(Some(6), false, after(4600)), None);
    assert_eq!(wait.over(Some(6), false, after(4700)), Some(Found::Checked));
}

#[test]
fn a_server_that_says_nothing_counts_after_a_longer_silence_and_one_at_work_only_to_the_limit() {
    let start = Instant::now();
    let mut silent = silence(5, None, start);
    assert_eq!(silent.over(None, false, start + QUIET), None);
    assert_eq!(silent.over(None, false, start + SILENT), Some(Found::Checked));
    let mut unchanged = silence(0, Some(2), start);
    assert_eq!(unchanged.over(Some(2), false, start + QUIET), Some(Found::Checked));
    let mut busy = silence(5, Some(2), start);
    assert_eq!(busy.over(Some(2), true, start + LIMIT / 2), None);
    assert_eq!(busy.over(Some(2), true, start + LIMIT), Some(Found::Late));
    assert_eq!(busy.over(Some(7), true, start + LIMIT), Some(Found::Checked));
}

#[test]
fn a_check_opens_the_file_and_ends_with_its_cancellation_or_its_server() {
    let (_scratch, root, real) = project("agent-problems", LIB);
    let state = LspState::default();
    let server = starting_server();
    add_slot(&state, &root, ide_lsp::Language::Rust, State::Running(server.clone()));
    let inner = inner(&root, 1);
    let cancel = Cancellation::new();
    let start = |read| Checking::start(&inner, &state, real.clone(), Some(read), cancel.clone());
    let mut checking = start(LIB).ok().unwrap();
    assert!(server.is_borrowed(&uri::from_path(&root.join("src/lib.rs"))));
    let now = Instant::now();
    assert_eq!(checking.over(&state, now), None, "its server still starts");
    let late = checking.over(&state, now + LIMIT + QUIET).unwrap();
    assert!(late.is_err(), "nothing was checked: {late:?}");
    workspace(&state, &root).unwrap().slots.borrow_mut().clear();
    assert_eq!(checking.over(&state, now), Some(Err(LanguageError::NoServer)));
    cancel.cancel();
    assert_eq!(checking.over(&state, now), Some(Err(LanguageError::Cancelled)));
    assert_eq!(start(LIB).err(), Some(LanguageError::Cancelled));
}
