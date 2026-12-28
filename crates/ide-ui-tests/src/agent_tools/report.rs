//! What an agent reads of the tests and their runs.

use std::path::{Path, PathBuf};

use ide_test::board::{Board, Entry};
use ide_test::{Location, Scope, State, Tool};

use super::choosing::{Which, matching};
use crate::flow::Flow;

/// The most tests an answer lists.
const MOST: usize = 200;
/// The most failures an answer tells whole.
const FAILURES: usize = 40;
/// The most characters of one failure's message.
const MESSAGE: usize = 2000;
/// How many of the last lines of a run's output say why nothing ran.
const LINES: usize = 60;

fn word(state: State) -> &'static str {
    match state {
        State::NotRun => "not run",
        State::Running => "running",
        State::Passed => "passed",
        State::Failed => "failed",
        State::Skipped => "skipped",
    }
}

fn counts<'a>(entries: impl Iterator<Item = &'a Entry> + Clone) -> String {
    let states = [
        State::Passed,
        State::Failed,
        State::Skipped,
        State::Running,
        State::NotRun,
    ];
    let count = |state: State| entries.clone().filter(|entry| entry.state == state).count();
    let told: Vec<String> = (states.into_iter())
        .map(|state| (state, count(state)))
        .filter(|(state, count)| *count > 0 || matches!(state, State::Passed | State::Failed))
        .map(|(state, count)| format!("{count} {}", word(state)))
        .collect();
    told.join(", ")
}

fn place(at: Option<&Location>, shown: &dyn Fn(&Path) -> String) -> String {
    at.map_or_else(String::new, |at| format!(" ({}:{})", shown(&at.path), at.line))
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

pub(super) fn listed(
    board: &Board,
    folders: &[(Tool, PathBuf)],
    which: &Which,
    testing: bool,
    shown: &dyn Fn(&Path) -> String,
) -> String {
    let found = matching(board, folders, which);
    let mut lines = vec![format!(
        "{}{}",
        if testing { "Tests run now. " } else { "" },
        counts(found.iter().copied())
    )];
    lines.extend(found.iter().take(MOST).map(|entry| {
        let id = &entry.test.id;
        let at = place(entry.test.location.as_ref(), shown);
        format!("{}: {} {}{at}", word(entry.state), id.package, id.name)
    }));
    if found.len() > MOST {
        lines.push(format!("… and {} more; narrow it by name or file.", found.len() - MOST));
    }
    if board.entries().is_empty() {
        lines.push("The panel knows no tests yet; a run finds them.".to_owned());
    }
    lines.join("\n")
}

pub(super) fn ran(flow: &Flow, runs: &[(Tool, Scope)], late: bool, shown: &dyn Fn(&Path) -> String) -> String {
    let entries: Vec<&Entry> = (runs.iter())
        .flat_map(|(tool, scope)| flow.board.within(*tool, scope))
        .collect();
    let mut told = told(&entries, late, shown);
    let ran = entries.iter().any(|entry| !matches!(entry.state, State::NotRun));
    if let Some(problem) = flow.problem().filter(|_| !late) {
        told.push(problem.to_owned());
    }
    if !late && (!ran || flow.problem().is_some()) {
        let output: Vec<&str> = flow.output().lines().collect();
        let from = output.len().saturating_sub(LINES);
        told.push(format!("The end of the output:\n{}", output[from..].join("\n")));
    }
    told.join("\n")
}

fn told(entries: &[&Entry], late: bool, shown: &dyn Fn(&Path) -> String) -> Vec<String> {
    let mut told = vec![format!(
        "{}{}",
        if late {
            "The tests still run; `tests` shows how they stand. So far: "
        } else {
            ""
        },
        counts(entries.iter().copied())
    )];
    let failed: Vec<&&Entry> = entries.iter().filter(|entry| entry.state == State::Failed).collect();
    told.extend(failed.iter().take(FAILURES).map(|entry| {
        let at = place(entry.failure.as_ref().or(entry.test.location.as_ref()), shown);
        let message = cut(entry.message.as_deref().unwrap_or_default().trim(), MESSAGE);
        format!(
            "\nfailed: {} {}{at}\n{message}",
            entry.test.id.package, entry.test.id.name
        )
    }));
    if failed.len() > FAILURES {
        told.push(format!("… and {} more failures.", failed.len() - FAILURES));
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Board {
        let mut board = Board::default();
        let list = r#"{"event":"collected","id":"tests/test_a.py::test_adds","path":"tests/test_a.py","line":1}
{"event":"collected","id":"tests/test_a.py::test_ends","path":"tests/test_a.py","line":5}"#;
        board.listed(Tool::Pytest, Tool::Pytest.listed(Path::new("/p"), list).unwrap());
        board
    }

    #[test]
    fn a_listing_counts_and_names_each_test_with_its_state() {
        let text = listed(&board(), &[], &Which::default(), true, &|path| {
            path.display().to_string()
        });
        assert!(
            text.starts_with("Tests run now. 0 passed, 0 failed, 2 not run\n"),
            "{text}"
        );
        assert_eq!(text.lines().count(), 3);
        assert!(
            listed(&Board::default(), &[], &Which::default(), false, &|_| String::new()).contains("a run finds them")
        );
    }

    #[test]
    fn a_failure_is_told_with_its_place_and_a_long_message_cut() {
        let mut entry = board().entries()[0].clone();
        entry.state = State::Failed;
        entry.message = Some("x".repeat(MESSAGE + 5));
        entry.failure = Some(Location {
            path: "/p/tests/test_a.py".into(),
            line: 7,
        });
        let text = told(&[&entry], false, &|path| path.display().to_string()).join("\n");
        assert!(text.starts_with("0 passed, 1 failed\n"), "{text}");
        assert!(text.contains("(/p/tests/test_a.py:7)") && text.ends_with('…'));
        assert!(told(&[&entry], true, &|_| String::new())[0].starts_with("The tests still run"));
    }
}
