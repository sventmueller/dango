//! The latest edits of an editor by line and column, which carry a server's diagnostics for an older version of the
//! text to where that text is now.

use std::collections::VecDeque;

use ide_document::{Change, Revision};
use ide_lsp::lsp_types::{Position, Range};
use ide_lsp::offsets;

/// How many edits are kept; diagnostics for a version from before them stay where the server put them.
const KEPT: usize = 256;

/// One edit, without its text.
#[derive(Debug, Clone, Copy)]
struct Step {
    revision: Revision,
    start: Position,
    old_end: Position,
    new_end: Position,
}

impl Step {
    fn of(change: &Change) -> Step {
        let replaced = offsets::change_range(change);
        let place = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
        Step {
            revision: change.revision,
            start: replaced.start,
            old_end: replaced.end,
            new_end: Position::new(place(change.new_end.line), place(change.new_end.utf16)),
        }
    }

    /// Where `at`, not before the end of what the edit replaced, is after it.
    fn moved(&self, at: Position) -> Position {
        if at.line == self.old_end.line {
            let behind = at.character.saturating_sub(self.old_end.character);
            Position::new(self.new_end.line, self.new_end.character.saturating_add(behind))
        } else {
            let below = at.line.saturating_sub(self.old_end.line);
            Position::new(self.new_end.line.saturating_add(below), at.character)
        }
    }

    /// Moves `range` as `Change::carry` moves offsets.
    fn carry(&self, range: Range) -> Range {
        if range.end <= self.start {
            range
        } else if range.start >= self.old_end {
            Range::new(self.moved(range.start), self.moved(range.end))
        } else {
            let end = if range.end <= self.old_end {
                self.new_end
            } else {
                self.moved(range.end)
            };
            Range::new(range.start.min(self.start), end)
        }
    }
}

/// The last `KEPT` edits, the newest last, each making the revision after the one before.
#[derive(Debug, Default)]
pub(crate) struct Recent {
    steps: VecDeque<Step>,
}

impl Recent {
    pub(crate) fn record(&mut self, change: &Change) {
        let next = self.steps.back().map(|last| last.revision.get() + 1);
        if next != Some(change.revision.get()) {
            self.steps.clear();
        }
        if self.steps.len() == KEPT {
            self.steps.pop_front();
        }
        self.steps.push_back(Step::of(change));
    }

    /// The edits between `version` of the text, as a server names it, and its revision `now`; none where the version
    /// does not tell, as some servers send none, always 0 or a count of their own.
    pub(crate) fn since(&self, version: Option<i32>, now: Revision) -> Since {
        let steps: Option<Vec<Step>> = version
            .and_then(|version| u64::try_from(version).ok())
            .filter(|version| (1..now.get()).contains(version))
            .and_then(|version| {
                let first = self.steps.front()?.revision.get();
                let known = self.steps.back()?.revision == now;
                let skip = usize::try_from((version + 1).checked_sub(first)?).ok()?;
                known.then(|| self.steps.iter().skip(skip).copied().collect())
            });
        Since(steps.unwrap_or_default())
    }
}

/// The edits made since the text a set of diagnostics is for, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Since(Vec<Step>);

impl Since {
    /// Where the text of `range` is after the edits.
    pub(crate) fn carry(&self, range: Range) -> Range {
        let range = Range::new(range.start, range.end.max(range.start));
        self.0.iter().fold(range, |range, step| step.carry(range))
    }
}

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;
    use crate::held::blocks::generated::{any, dice, document, edit};

    fn insert(document: &mut Document, recent: &mut Recent, text: &str) {
        let change = document
            .apply(Edit {
                range_utf16: 0..0,
                text: text.into(),
            })
            .unwrap();
        recent.record(&change);
    }

    fn at_line(line: u32) -> Range {
        Range::new(Position::new(line, 1), Position::new(line, 3))
    }

    #[test]
    fn diagnostics_of_an_older_version_go_down_with_the_lines_inserted_since() {
        let (mut document, mut recent) = (Document::untitled("one\ntwo\n"), Recent::default());
        insert(&mut document, &mut recent, "zero\n");
        let version = i32::try_from(document.revision().get()).unwrap();
        insert(&mut document, &mut recent, "a\nb\n");
        let now = document.revision();
        assert_eq!(recent.since(Some(version), now).carry(at_line(1)), at_line(3));
        assert_eq!(recent.since(Some(version + 1), now).carry(at_line(1)), at_line(1));
    }

    #[test]
    fn a_version_that_does_not_tell_leaves_diagnostics_where_they_are() {
        let (mut document, mut recent) = (Document::untitled("one\n"), Recent::default());
        for _ in 0..3 {
            insert(&mut document, &mut recent, "\n");
        }
        for version in [None, Some(0), Some(-1), Some(3), Some(4), Some(i32::MAX)] {
            let since = recent.since(version, document.revision());
            assert_eq!(since.carry(at_line(1)), at_line(1), "{version:?}");
        }
        let since = recent.since(Some(1), Revision::new(9));
        assert_eq!(since.carry(at_line(1)), at_line(1), "edits it did not hear of");
    }

    #[test]
    fn only_the_latest_edits_are_kept_and_only_those_of_one_document() {
        let (mut document, mut recent) = (Document::untitled("one\n"), Recent::default());
        for _ in 0..=KEPT {
            insert(&mut document, &mut recent, "\n");
        }
        assert_eq!(recent.steps.len(), KEPT);
        let now = document.revision();
        let all = u32::try_from(KEPT).unwrap();
        assert_eq!(recent.since(Some(1), now).carry(at_line(0)), at_line(all));
        insert(&mut document, &mut recent, "\n");
        let since = recent.since(Some(1), document.revision());
        assert_eq!(since.carry(at_line(0)), at_line(0), "beyond the edits kept");
        insert(&mut Document::untitled("other"), &mut recent, "x");
        assert_eq!(recent.steps.len(), 1);
    }

    #[test]
    fn a_range_that_ends_before_it_starts_is_empty() {
        let (mut document, mut recent) = (Document::untitled("one\ntwo\n"), Recent::default());
        insert(&mut document, &mut recent, "x");
        insert(&mut document, &mut recent, "\n");
        let backwards = Range::new(Position::new(1, 2), Position::new(0, 0));
        let place = Position::new(2, 2);
        let since = recent.since(Some(1), document.revision());
        assert_eq!(since.carry(backwards), Range::new(place, place));
    }

    #[test]
    fn positions_move_as_offsets_do() {
        for seed in 0..40 {
            let mut dice = dice(seed);
            let mut document = document(&mut dice, 30);
            let mut recent = Recent::default();
            recent.record(&edit(&mut document, &mut dice));
            let version = i32::try_from(document.revision().get()).unwrap();
            let old = document.text().clone();
            let mut expected = any(&mut dice, old.len_utf16(), 20);
            let sent: Vec<Range> = expected
                .iter()
                .map(|range| {
                    let at = |offset| offsets::position(&old, offset).unwrap();
                    Range::new(at(range.start), at(range.end))
                })
                .collect();
            for _ in 0..20 {
                let change = edit(&mut document, &mut dice);
                recent.record(&change);
                for range in &mut expected {
                    change.carry(range);
                }
            }
            let since = recent.since(Some(version), document.revision());
            let carried: Vec<_> = sent
                .iter()
                .map(|range| offsets::range(document.text(), since.carry(*range)))
                .collect();
            assert_eq!(carried, expected, "seed {seed}");
        }
    }
}
