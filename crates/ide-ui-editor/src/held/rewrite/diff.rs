//! The proposal of a rewriting as a diff to its passage (E571), as the text and marks the panel shows; made on the
//! thread the answer comes in on.

use std::ops::Range;
use std::time::{Duration, Instant};

use ide_document::merge::{self, ComparedLine, LineChange};

use crate::diff_marks::{self, Marked, Placed};

/// Unchanged lines shown around each change.
const CONTEXT: usize = 3;
/// How long finding the changed words may take.
const MARK_TIME: Duration = Duration::from_millis(30);
/// What stands between two runs of changes.
const LEFT_OUT: &str = "⋯";

/// A diff ready to show; ranges are in UTF-16 units of its text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sheet {
    pub(crate) text: String,
    /// The lines only one side has, their signs included.
    pub(crate) changed: Vec<(Range<usize>, LineChange)>,
    /// The rows that stand for lines left out.
    pub(crate) left_out: Vec<Range<usize>>,
    /// The changed words.
    pub(crate) marked: Marked,
    pub(crate) rows: usize,
}

impl Sheet {
    /// The diff from `passage` to `proposal`; of one that is not `whole` yet, only as far as it came, so that lines
    /// the model has not reached do not show as removed.
    pub(crate) fn new(passage: &str, proposal: &str, whole: bool) -> Sheet {
        let (mut old, new) = (ended(passage), ended(proposal));
        if !whole {
            old = reached(&old, &new);
        }
        Sheet::of(&merge::compare(&old, &new, CONTEXT))
    }

    /// Whether the proposal changes anything.
    pub(crate) fn changes(&self) -> bool {
        !self.changed.is_empty()
    }

    fn of(hunks: &[Vec<ComparedLine>]) -> Sheet {
        let mut sheet = Sheet::default();
        let mut placed = Vec::new();
        let mut at = 0;
        let mut row = |sheet: &mut Sheet, line: &str| {
            if sheet.rows > 0 {
                sheet.text.push('\n');
                at += 1;
            }
            let start = at;
            sheet.text.push_str(line);
            at += line.encode_utf16().count();
            sheet.rows += 1;
            start..at
        };
        for (index, hunk) in hunks.iter().enumerate() {
            if index > 0 {
                let range = row(&mut sheet, LEFT_OUT);
                sheet.left_out.push(range);
            }
            for line in hunk {
                let sign = match line.change {
                    LineChange::Same => ' ',
                    LineChange::Removed => '−',
                    LineChange::Added => '+',
                };
                let range = row(&mut sheet, &format!("{sign} {}", line.text));
                placed.push(Placed {
                    row: range.start,
                    text: range.start + 2,
                });
                if line.change != LineChange::Same {
                    sheet.changed.push((range, line.change));
                }
            }
        }
        sheet.marked = diff_marks::find(hunks, &placed, Instant::now() + MARK_TIME);
        sheet
    }
}

/// `text` with a line break at its end, so that its last line compares as the others do.
fn ended(text: &str) -> String {
    let mut text = text.to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// The lines of `old` that `new`, a text still being written, replaces so far: up to the last line both have, and
/// after it as many as the new text has.
fn reached(old: &str, new: &str) -> String {
    let lines: Vec<&str> = old.split_inclusive('\n').collect();
    let written = new.split_inclusive('\n').count();
    let hunks = merge::compare(old, new, lines.len() + written);
    let common = hunks.iter().flatten().rev().find_map(|line| line.old.zip(line.new));
    let count = match (hunks.is_empty(), common) {
        (true, _) => lines.len(),
        (false, Some((o, n))) => o + (written - n),
        (false, None) => written,
    };
    lines[..count.min(lines.len())].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proposal_shows_its_changes_with_three_lines_around_them() {
        let old: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let new = old.replace("line 2\n", "line two\n").replace("line 18\n", "");
        let sheet = Sheet::new(&old, &new, true);
        let rows: Vec<&str> = sheet.text.lines().collect();
        assert_eq!(rows[..3], ["  line 1", "− line 2", "+ line two"]);
        assert_eq!(rows[6], "⋯");
        assert_eq!(
            rows[7..],
            [
                "  line 15",
                "  line 16",
                "  line 17",
                "− line 18",
                "  line 19",
                "  line 20"
            ]
        );
        assert_eq!(sheet.rows, rows.len());
        assert_eq!(sheet.changed[0], (9..17, LineChange::Removed));
        assert_eq!(sheet.changed.len(), 3);
        let word = |range: &Range<usize>| {
            sheet
                .text
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>()
        };
        assert_eq!(word(&sheet.changed[1].0), "+ line two");
        assert_eq!(word(&sheet.left_out[0]), "⋯");
        assert_eq!(word(&sheet.marked.words[0].0), "2");
    }

    #[test]
    fn a_missing_line_break_at_the_end_is_no_change_and_new_text_is_all_added() {
        assert!(!Sheet::new("a\nb", "a\nb", true).changes());
        let grown = Sheet::new("a", "a\nb", true);
        assert_eq!(grown.text, "  a\n+ b");
        let inserted = Sheet::new("", "a\nb\n", true);
        assert_eq!(inserted.text, "+ a\n+ b");
        let deleted = Sheet::new("a\n", "", true);
        assert_eq!(deleted.text, "− a");
    }

    #[test]
    fn an_answer_still_coming_does_not_remove_what_it_has_not_reached() {
        let old = "a\nb\nc\nd\ne\n";
        assert_eq!(Sheet::new(old, "a\nB", false).text, "  a\n− b\n+ B");
        assert_eq!(Sheet::new(old, "X", false).text, "− a\n+ X");
        assert_eq!(Sheet::new(old, "a\nb\nc\n", false).text, "");
        assert_eq!(
            Sheet::new(old, "a\nB\nc\nD", false).text,
            "  a\n− b\n+ B\n  c\n− d\n+ D"
        );
        assert_eq!(Sheet::new("", "a\nb", false).text, "+ a\n+ b");
    }
}
