//! What the Tests panel decides without AppKit (E98): the commands of a row, the tests a row runs, the status line's
//! summary and the gutter's marks of one file.

use std::collections::HashMap;

use ide_test::board::{Board, Node};
use ide_test::coverage::Unavailable;
use ide_test::{Scope, State, Tool};
use splat_i18n::{t, tf};

/// What the context menu offers on a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowCommand {
    Run,
    Debug,
    ShowOutput,
}

impl RowCommand {
    pub(crate) fn title(self) -> &'static str {
        match self {
            RowCommand::Run => t("Ausführen"),
            RowCommand::Debug => t("Debuggen"),
            RowCommand::ShowOutput => t("Ausgabe zeigen"),
        }
    }
}

/// What the context menu offers on a row of `node`; only a single test can be debugged.
pub(crate) fn row_commands(node: &Node) -> Vec<RowCommand> {
    match node {
        Node::Test(_) => vec![RowCommand::Run, RowCommand::Debug, RowCommand::ShowOutput],
        Node::Package(..) | Node::File(..) => vec![RowCommand::Run, RowCommand::ShowOutput],
    }
}

/// The tool and scope that run the tests of `node`; a package without a name stands for all of its tool's tests.
pub(crate) fn scope_of(board: &Board, node: &Node) -> Option<(Tool, Scope)> {
    match node {
        Node::Package(tool, package) if package.is_empty() => Some((*tool, Scope::All)),
        Node::Package(tool, package) => Some((*tool, Scope::Package(package.clone()))),
        Node::File(tool, _, file) => Some((*tool, Scope::File(file.clone()))),
        Node::Test(index) => board.scope_of(*index),
    }
}

/// What the status line says after the runs ended.
pub(crate) fn summary(board: &Board) -> String {
    let count = |state: State| board.entries().iter().filter(|e| e.state == state).count().to_string();
    tf(
        "{} bestanden, {} fehlgeschlagen, {} übersprungen",
        &[&count(State::Passed), &count(State::Failed), &count(State::Skipped)],
    )
}

/// What the activity view and the status line call a run of `tool`.
pub(crate) fn run_label(tool: Tool, listing: bool) -> String {
    if listing {
        tf("{} auflisten", &[tool.name()])
    } else {
        tf("{} ausführen", &[tool.name()])
    }
}

/// What the panel says when `tool` could not list the tests: that, and the last line it printed, which names the cause.
pub(crate) fn listing_refused(tool: Tool, output: Option<&str>) -> String {
    let said = tf("{} konnte die Tests nicht auflisten.", &[tool.name()]);
    match output.and_then(|output| output.lines().map(str::trim).rfind(|line| !line.is_empty())) {
        Some(cause) => format!("{said} {cause}"),
        None => said,
    }
}

/// What the panel says of `tool`, which cannot run with coverage.
pub(crate) fn unavailable(tool: Tool, why: Unavailable) -> String {
    match why {
        Unavailable::Missing(program) => tf("Abdeckung für {} braucht {}.", &[tool.name(), program]),
        Unavailable::Unsupported => tf("{} misst keine Abdeckung.", &[tool.name()]),
    }
}

/// One file's tests for the gutter, so it looks up each line it draws instead of going through every test.
#[derive(Default)]
pub(crate) struct Marks {
    /// The document's revision `found` was read at.
    pub(crate) read: Option<ide_document::Revision>,
    /// The revision whose text a lane reads now.
    pub(crate) reading: Option<ide_document::Revision>,
    /// The tests the text shows, by function name and line from 1.
    pub(crate) found: Vec<(String, u32)>,
    /// The revisions of the board and the document `by_line` is of.
    pub(crate) shown: Option<(u64, ide_document::Revision)>,
    /// The state of the test at each line from 1.
    pub(crate) by_line: HashMap<u32, State>,
}

impl Marks {
    /// Whether the marks drawn are those of the board's and the document's revision now.
    pub(crate) fn fresh(&self, board: u64, document: ide_document::Revision) -> bool {
        self.shown == Some((board, document))
    }

    /// Takes the states of `board`'s tests in the file, by line, as of the board's and the document's revision.
    pub(crate) fn show(&mut self, board: &Board, path: &std::path::Path, document: ide_document::Revision) {
        let mut by_line = HashMap::new();
        for (line, entry) in board.tests_in(path) {
            by_line.entry(line).or_insert(entry.state);
        }
        self.shown = Some((board.revision(), document));
        self.by_line = by_line;
    }

    /// Takes the tests `found` in the text at `revision`, unless a later text was read since; whether it took them.
    pub(crate) fn take(&mut self, revision: ide_document::Revision, found: &[(String, u32)]) -> bool {
        if self.reading == Some(revision) {
            self.reading = None;
        }
        if self.read.is_some_and(|read| read >= revision) {
            return false;
        }
        self.read = Some(revision);
        self.found = found.to_vec();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_test_offers_debugging() {
        let file = Node::File(Tool::Cargo, "app".into(), "src/lib.rs".into());
        assert_eq!(row_commands(&file), [RowCommand::Run, RowCommand::ShowOutput]);
        assert_eq!(
            row_commands(&Node::Test(0)),
            [RowCommand::Run, RowCommand::Debug, RowCommand::ShowOutput]
        );
        assert_eq!(
            row_commands(&Node::Package(Tool::Go, "pkg".into())),
            [RowCommand::Run, RowCommand::ShowOutput]
        );
    }

    #[test]
    fn each_command_has_a_title_of_its_own() {
        let titles: std::collections::HashSet<_> = [RowCommand::Run, RowCommand::Debug, RowCommand::ShowOutput]
            .iter()
            .map(|c| c.title())
            .collect();
        assert_eq!(titles.len(), 3);
    }

    #[test]
    fn a_row_runs_its_package_its_file_or_every_test_of_its_tool() {
        let board = Board::default();
        assert_eq!(
            scope_of(&board, &Node::Package(Tool::Go, String::new())),
            Some((Tool::Go, Scope::All))
        );
        assert_eq!(
            scope_of(&board, &Node::Package(Tool::Go, "pkg".into())),
            Some((Tool::Go, Scope::Package("pkg".into())))
        );
        assert_eq!(
            scope_of(
                &board,
                &Node::File(Tool::Pytest, "tests".into(), "tests/test_a.py".into())
            ),
            Some((Tool::Pytest, Scope::File("tests/test_a.py".into())))
        );
        assert_eq!(scope_of(&board, &Node::Test(3)), None);
    }

    #[test]
    fn the_summary_counts_each_outcome() {
        let summary = summary(&Board::default());
        assert_eq!(
            summary,
            tf("{} bestanden, {} fehlgeschlagen, {} übersprungen", &["0", "0", "0"])
        );
    }

    #[test]
    fn a_listing_and_a_run_are_named_apart() {
        assert_ne!(run_label(Tool::Cargo, true), run_label(Tool::Cargo, false));
        assert!(run_label(Tool::Go, false).contains(Tool::Go.name()));
    }

    #[test]
    fn marks_take_a_later_text_only_and_end_the_read_they_waited_for() {
        let first = ide_document::Revision::new(2);
        let mut marks = Marks {
            reading: Some(first),
            ..Marks::default()
        };
        assert!(marks.take(first, &[("adds".into(), 3)]));
        assert_eq!(marks.reading, None);
        assert_eq!(marks.found, [("adds".to_string(), 3)]);
        assert!(!marks.take(first, &[]), "the same text again changes nothing");
        assert_eq!(marks.found.len(), 1);
    }

    #[test]
    fn marks_are_fresh_for_the_revisions_they_were_shown_at() {
        let document = ide_document::Revision::FIRST;
        let board = Board::default();
        let mut marks = Marks::default();
        assert!(!marks.fresh(board.revision(), document));
        marks.show(&board, std::path::Path::new("/p/a_test.go"), document);
        assert!(marks.fresh(board.revision(), document));
        assert!(marks.by_line.is_empty());
        assert!(!marks.fresh(board.revision() + 1, document));
    }
}
