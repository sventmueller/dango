//! The tree of the Tests panel as its outline shows it: the board's rows, the row of each node, the nodes below each
//! one, and what a new tree changed about it.

use ide_test::board::{Node, Row};
use ide_ui_common::panel::Levels;

/// What the rows shown last and the new ones differ in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Nothing,
    /// The label or state of some rows, so the outline keeps its rows and shows them again in place.
    Looks,
    /// The rows themselves, so the outline reads them anew.
    Shape,
}

/// The rows the panel shows, packages before their files and tests.
#[derive(Default)]
pub(super) struct Listing {
    rows: Vec<Row>,
    levels: Levels<Node>,
}

impl Listing {
    /// Takes `rows` in place of the ones before.
    pub(super) fn show(&mut self, rows: Vec<Row>) -> Change {
        let change = change(&self.rows, &rows);
        if change == Change::Shape {
            self.levels = Levels::of(rows.iter().map(|row| (row.level, &row.node)));
        }
        self.rows = rows;
        change
    }

    #[cfg(feature = "selftest")]
    pub(super) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(super) fn row(&self, node: &Node) -> Option<&Row> {
        self.rows.get(self.levels.position(node)?)
    }

    /// The nodes one level under `parent`, or the packages for none.
    pub(super) fn children(&self, parent: Option<&Node>) -> &[Node] {
        self.levels.children(parent)
    }
}

fn change(old: &[Row], new: &[Row]) -> Change {
    let same_shape = old.len() == new.len() && old.iter().zip(new).all(|(a, b)| a.level == b.level && a.node == b.node);
    if !same_shape {
        Change::Shape
    } else if old
        .iter()
        .zip(new)
        .any(|(a, b)| a.label != b.label || a.state != b.state)
    {
        Change::Looks
    } else {
        Change::Nothing
    }
}

#[cfg(test)]
mod tests {
    use ide_test::{State, Tool};

    use super::*;

    fn row(level: usize, node: Node, state: State) -> Row {
        Row {
            level,
            label: String::new(),
            state,
            node,
        }
    }

    #[test]
    fn a_state_redraws_the_rows_in_place_and_a_new_row_reads_them_anew() {
        let file = Node::File(Tool::Go, "a".into(), "a_test.go".into());
        let rows = |state| {
            vec![
                row(0, Node::Package(Tool::Go, "a".into()), State::NotRun),
                row(1, file.clone(), State::NotRun),
                row(2, Node::Test(0), State::NotRun),
                row(2, Node::Test(1), state),
            ]
        };
        let mut listing = Listing::default();
        assert_eq!(listing.show(Vec::new()), Change::Nothing);
        assert_eq!(listing.show(rows(State::NotRun)), Change::Shape);
        assert_eq!(listing.show(rows(State::NotRun)), Change::Nothing);
        assert_eq!(listing.show(rows(State::Failed)), Change::Looks);
        assert_eq!(listing.row(&Node::Test(1)).map(|row| row.state), Some(State::Failed));
        assert_eq!(listing.children(Some(&file)), [Node::Test(0), Node::Test(1)]);
        assert_eq!(listing.show(rows(State::Failed)[2..].to_vec()), Change::Shape);
        assert!(listing.row(&file).is_none(), "a node without a row is gone");
    }
}
