//! The rows of the history as the table has them: what a new state changes in the table, the heights rows had, and
//! what a tap on one does.

use std::collections::HashMap;
use std::ops::Range;

use ide_companion::Role;

use crate::feed::{Row, Sending, differing};

/// The height a row is taken to have before it showed.
pub(crate) const ESTIMATE: f64 = 64.0;

/// What the table does to show new rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Nothing,
    /// So much differs that the whole table is loaded again.
    Reload,
    Rows {
        /// The rows whose cells are built again.
        again: Vec<usize>,
        gone: Range<usize>,
        new: Range<usize>,
    },
}

/// What a tap on a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tap {
    /// Opens or closes the thought under this id.
    Thought(u64),
    /// Opens or closes the group of tool calls under this id.
    Tools(u64),
    /// Offers the ways to send this prompt, whose arrival is unclear.
    Offer(String),
    /// Sends this prompt again.
    Retry(String),
    /// Puts this prompt back into the input field.
    Recall(String),
}

#[derive(Debug, Default)]
pub(crate) struct Rows {
    rows: Vec<Row>,
    /// The heights rows had when they last showed, by index, which spare the rows above a jump as they come in.
    heights: HashMap<usize, f64>,
}

impl Rows {
    pub(crate) fn all(&self) -> &[Row] {
        &self.rows
    }

    pub(crate) fn get(&self, at: usize) -> Option<&Row> {
        self.rows.get(at)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// A prompt sent from here has not shown up in the thread yet.
    pub(crate) fn waits(&self) -> bool {
        self.rows.iter().any(|row| matches!(row, Row::Prompt { .. }))
    }

    /// Takes `rows` in place of those shown and gives what that changes in the table; only the rows that stay as they
    /// are keep their heights.
    pub(crate) fn replace(&mut self, rows: Vec<Row>) -> Change {
        if self.rows == rows {
            return Change::Nothing;
        }
        let changed = differing(&self.rows, &rows);
        let (old, new) = (self.rows.len(), rows.len());
        self.rows = rows;
        let Some(again) = changed else {
            self.heights.clear();
            return Change::Reload;
        };
        let common = old.min(new);
        self.heights.retain(|row, _| *row < common && !again.contains(row));
        Change::Rows {
            again,
            gone: common..old,
            new: common..new,
        }
    }

    /// Takes `rows` after the group of tool calls at `at` opened or closed; gives the calls that go and those that come
    /// below it.
    pub(crate) fn toggle(&mut self, at: usize, rows: Vec<Row>) -> (Range<usize>, Range<usize>) {
        let gone = calls(&self.rows, at);
        self.rows = rows;
        self.heights.retain(|row, _| *row <= at);
        (gone, calls(&self.rows, at))
    }

    /// Row `at` showed `height` high.
    pub(crate) fn showed(&mut self, at: usize, height: f64) {
        if height > 0.0 {
            self.heights.insert(at, height);
        }
    }

    /// The height row `at` had when it last showed, else [`ESTIMATE`].
    pub(crate) fn height(&self, at: usize) -> f64 {
        self.heights.get(&at).copied().unwrap_or(ESTIMATE)
    }

    /// What a tap on row `at` does, if anything.
    pub(crate) fn tap(&self, at: usize) -> Option<Tap> {
        match self.rows.get(at)? {
            Row::Line(line) => (line.role == Role::Thought).then_some(Tap::Thought(line.id)),
            Row::Tools { id, .. } => Some(Tap::Tools(*id)),
            Row::Prompt {
                id,
                state: Sending::Unclear,
                ..
            } => Some(Tap::Offer(id.clone())),
            Row::Prompt { id, state, .. } if state.retries() => Some(Tap::Retry(id.clone())),
            Row::Prompt { id, state, .. } if state.recalls() => Some(Tap::Recall(id.clone())),
            Row::Prompt { .. } | Row::Pictures { .. } | Row::Compacting | Row::Trimmed => None,
        }
    }
}

/// The tool calls right below the group at `at`.
fn calls(rows: &[Row], at: usize) -> Range<usize> {
    let first = at + 1;
    let count = (rows.iter().skip(first))
        .take_while(|row| matches!(row, Row::Line(line) if line.role == Role::Tool))
        .count();
    first..first + count
}

#[cfg(test)]
mod tests {
    use ide_companion::prompts::Unsent;

    use super::super::samples::line;
    use super::*;

    fn said(id: u64, text: &str) -> Row {
        Row::Line(line(id, Role::Agent, text))
    }

    fn call(id: u64) -> Row {
        Row::Line(line(id, Role::Tool, "cargo test"))
    }

    fn tools() -> Row {
        Row::Tools {
            id: 7,
            count: 2,
            unfinished: 0,
        }
    }

    fn prompt(state: Sending) -> Row {
        Row::Prompt {
            id: "c".into(),
            text: "Go on".into(),
            images: Vec::new(),
            state,
        }
    }

    #[test]
    fn a_text_that_grows_and_a_new_line_touch_only_their_rows() {
        let mut rows = Rows::default();
        assert_eq!(rows.replace(Vec::new()), Change::Nothing);
        assert_eq!(rows.replace(vec![said(1, "a"), said(2, "b")]), Change::Reload);
        rows.showed(0, 90.0);
        rows.showed(1, 40.0);
        let grown = vec![said(1, "a"), said(2, "bc"), said(3, "d")];
        assert_eq!(
            rows.replace(grown.clone()),
            Change::Rows {
                again: vec![1],
                gone: 2..2,
                new: 2..3
            }
        );
        assert!(
            (rows.height(0) - 90.0).abs() < f64::EPSILON,
            "an unchanged row keeps its height"
        );
        assert!(
            (rows.height(1) - ESTIMATE).abs() < f64::EPSILON,
            "a changed one does not"
        );
        assert_eq!(rows.replace(grown), Change::Nothing);
        assert_eq!(
            rows.replace(vec![said(1, "a")]),
            Change::Rows {
                again: vec![],
                gone: 1..3,
                new: 1..1
            }
        );
    }

    #[test]
    fn a_thread_that_differs_throughout_is_loaded_again_and_forgets_its_heights() {
        let mut rows = Rows::default();
        rows.replace((0..20).map(|n| said(n, "x")).collect());
        rows.showed(3, 200.0);
        assert_eq!(rows.replace((100..120).map(|n| said(n, "x")).collect()), Change::Reload);
        assert!((rows.height(3) - ESTIMATE).abs() < f64::EPSILON);
    }

    #[test]
    fn a_group_of_calls_opens_and_closes_only_what_is_right_below_it() {
        let mut rows = Rows::default();
        rows.replace(vec![said(1, "a"), tools(), said(9, "b"), call(10)]);
        let open = vec![said(1, "a"), tools(), call(7), call(8), said(9, "b"), call(10)];
        assert_eq!(rows.toggle(1, open), (2..2, 2..4));
        let closed = vec![said(1, "a"), tools(), said(9, "b"), call(10)];
        assert_eq!(rows.toggle(1, closed), (2..4, 2..2));
    }

    #[test]
    fn a_height_of_nothing_is_no_height() {
        let mut rows = Rows::default();
        rows.showed(0, 0.0);
        assert!((rows.height(0) - ESTIMATE).abs() < f64::EPSILON);
    }

    #[test]
    fn a_tap_does_what_the_row_s_state_allows() {
        let mut rows = Rows::default();
        let cases = [
            (said(1, "a"), None),
            (Row::Line(line(2, Role::Thought, "Hm")), Some(Tap::Thought(2))),
            (tools(), Some(Tap::Tools(7))),
            (prompt(Sending::Pending), None),
            (prompt(Sending::Queued), None),
            (prompt(Sending::Unclear), Some(Tap::Offer("c".into()))),
            (prompt(Sending::Failed("offline".into())), Some(Tap::Retry("c".into()))),
            (prompt(Sending::Refused("ended".into())), Some(Tap::Retry("c".into()))),
            (prompt(Sending::Unsent(Unsent::Expired)), Some(Tap::Recall("c".into()))),
            (Row::Compacting, None),
            (Row::Trimmed, None),
        ];
        rows.replace(cases.iter().map(|(row, _)| row.clone()).collect());
        for (at, (row, tap)) in cases.iter().enumerate() {
            assert_eq!(rows.tap(at), *tap, "{row:?}");
        }
        assert_eq!(rows.tap(cases.len()), None);
        assert!(rows.waits());
    }
}
