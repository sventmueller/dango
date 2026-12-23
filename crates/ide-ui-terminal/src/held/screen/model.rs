//! What a frame of a terminal view shows and when it is due, without AppKit.

use std::cell::Cell;
use std::time::{Duration, Instant};

use ide_terminal::{Highlight, Snapshot};

/// Output this long after the last snapshot is taken at once; output sooner waits for the display's next frame.
const FRAME: Duration = Duration::from_millis(8);

/// When the snapshot for new output is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    /// The view is hidden; it takes one once it shows again.
    Stale,
    /// One is due already.
    Pending,
    Now,
    /// With the display's next frame.
    Next,
}

/// The snapshots a view takes: when it took the last one, and whether output waits for the next.
#[derive(Default)]
pub(crate) struct Frames {
    /// Output arrived that the view does not show.
    stale: Cell<bool>,
    pending: Cell<bool>,
    last: Cell<Option<Instant>>,
}

impl Frames {
    /// When the snapshot for output that arrived at `now` is taken, in a view that is `hidden` or not.
    pub(crate) fn ask(&self, now: Instant, hidden: bool) -> Frame {
        if hidden {
            self.stale.set(true);
            return Frame::Stale;
        }
        if self.pending.get() {
            return Frame::Pending;
        }
        if self.last.get().is_none_or(|last| now - last >= FRAME) {
            return Frame::Now;
        }
        self.pending.set(true);
        Frame::Next
    }

    /// Notes that a snapshot was taken at `now`, which shows what a pending frame would have.
    pub(crate) fn taken(&self, now: Instant) {
        self.last.set(Some(now));
        self.stale.set(false);
        self.pending.set(false);
    }

    /// The view shows the latest frame of a renderer that takes them itself.
    pub(crate) fn up_to_date(&self) {
        self.stale.set(false);
    }

    /// Output came that the view shows only later.
    pub(crate) fn fall_behind(&self) {
        self.stale.set(true);
    }

    pub(crate) fn is_stale(&self) -> bool {
        self.stale.get()
    }

    /// Whether a frame of the display takes the snapshot now, which one in a view that is `hidden` only leaves waiting.
    pub(crate) fn display(&self, hidden: bool) -> bool {
        if !self.pending.replace(false) {
            return false;
        }
        if hidden {
            self.stale.set(true);
        }
        !hidden
    }

    /// Whether output waits for a snapshot, out of sight or for the display's next frame.
    pub(crate) fn waits(&self) -> bool {
        self.stale.get() || self.pending.get()
    }
}

/// Whether the cursor blinks: one the program wants blinking and visible, in a view that is `focused`, before the
/// program `exited`.
pub(crate) fn blinks(screen: Option<&Snapshot>, focused: bool, exited: bool) -> bool {
    focused && !exited && screen.is_some_and(|screen| screen.cursor.blinking && screen.cursor.visible)
}

/// The lines to draw again as `previous` gives way to `now`, whose `changed` lines differ: those, the lines of both
/// cursors and those the selection changed on; none where the whole view draws again, as without changed lines or once
/// the screen changed its shape.
pub(crate) fn redrawn_lines(
    previous: Option<&Snapshot>,
    now: &Snapshot,
    changed: Option<Vec<usize>>,
) -> Option<Vec<usize>> {
    let changed = changed?;
    let before = previous.filter(|before| before.lines == now.lines && before.columns == now.columns)?;
    let selected = selection_lines(before.selection, now.selection);
    Some(
        changed
            .into_iter()
            .chain([before.cursor.point.line, now.cursor.point.line])
            .chain(selected)
            .collect(),
    )
}

/// The line that says the program ended: where the cursor stands if that line is empty, else the next one, which may
/// be the line kept free below the grid.
pub(crate) fn final_line(screen: &Snapshot) -> usize {
    let cursor = screen.cursor.point;
    let blank = screen
        .rows
        .get(cursor.line)
        .is_some_and(|row| row.iter().all(|cell| cell.ch == ' ' || cell.ch == '\0'));
    if blank { cursor.line } else { cursor.line + 1 }
}

/// The lines that look different as the selection goes from `before` to `now`: those its ends passed over, or every
/// line of a block, whose columns span all of its lines.
fn selection_lines(before: Option<Highlight>, now: Option<Highlight>) -> Vec<usize> {
    let span = |h: Highlight| h.start.line..=h.end.line;
    match (before, now) {
        (a, b) if a == b => Vec::new(),
        (Some(a), Some(b)) if !a.block && !b.block => {
            let between = |x: usize, y: usize| x.min(y)..=x.max(y);
            between(a.start.line, b.start.line)
                .chain(between(a.end.line, b.end.line))
                .collect()
        }
        (a, b) => a
            .into_iter()
            .flat_map(span)
            .chain(b.into_iter().flat_map(span))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_draws_at_most_once_a_frame_and_not_while_hidden() {
        let frames = Frames::default();
        let now = Instant::now();
        assert_eq!(frames.ask(now, true), Frame::Stale);
        assert!(frames.is_stale());
        assert_eq!(frames.ask(now, false), Frame::Now);
        frames.taken(now);
        assert!(!frames.is_stale());
        let soon = now + Duration::from_millis(3);
        assert_eq!(frames.ask(soon, false), Frame::Next);
        assert_eq!(frames.ask(soon, false), Frame::Pending);
        frames.taken(soon);
        assert!(!frames.waits(), "a snapshot taken meanwhile serves the pending frame");
        assert_eq!(frames.ask(soon + FRAME, false), Frame::Now);
    }

    #[test]
    fn a_frame_of_the_display_takes_what_waits_unless_the_view_was_hidden_meanwhile() {
        let frames = Frames::default();
        let now = Instant::now();
        assert!(!frames.display(false), "nothing waits");
        frames.taken(now);
        assert_eq!(frames.ask(now, false), Frame::Next);
        assert!(frames.display(false));
        assert_eq!(frames.ask(now, false), Frame::Next);
        assert!(!frames.display(true));
        assert!(frames.is_stale(), "it is taken once the view shows");
    }

    #[test]
    fn a_selection_redraws_the_lines_its_ends_passed_and_a_block_all_of_its_lines() {
        let at = |line, column| ide_terminal::Point { line, column };
        let simple = |from: (usize, usize), to: (usize, usize)| Highlight {
            start: at(from.0, from.1),
            end: at(to.0, to.1),
            block: false,
        };
        let grown = selection_lines(Some(simple((2, 3), (5, 1))), Some(simple((2, 3), (7, 4))));
        assert_eq!(grown, [2, 5, 6, 7]);
        assert_eq!(
            selection_lines(Some(simple((2, 3), (5, 1))), Some(simple((2, 3), (5, 1)))),
            [0usize; 0]
        );
        assert_eq!(selection_lines(None, Some(simple((4, 0), (5, 2)))), [4, 5]);
        let block = Highlight {
            block: true,
            ..simple((1, 2), (3, 4))
        };
        assert_eq!(
            selection_lines(Some(block), Some(Highlight { end: at(3, 6), ..block })),
            [1, 2, 3, 1, 2, 3]
        );
    }
}
