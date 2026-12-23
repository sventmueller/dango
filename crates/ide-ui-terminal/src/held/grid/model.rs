//! The size of a terminal view's grid: which size the program was told last, and when it hears of a new one.

use std::cell::Cell;
use std::time::{Duration, Instant};

use ide_terminal::Size;

use crate::pace::{Due, Pace};

/// While a size is dragged, the grid reflows its scrollback and the program hears SIGWINCH at most this often.
const DRAG_GAP: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct GridSize {
    size: Cell<Option<Size>>,
    /// The view took another size while its window was out of sight, which the grid takes once the window shows.
    waits: Cell<bool>,
    drags: Pace,
}

/// What a view's new size does to its grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Nothing now: the grid has the size, a later look is due already, or the window is out of sight.
    Keep,
    /// The view fits its grid again after this wait, once `waited`.
    Later(Duration),
    /// The grid takes the size, the `first` one or in place of another.
    Take { first: bool },
}

impl GridSize {
    pub(crate) fn get(&self) -> Option<Size> {
        self.size.get()
    }

    /// The program starts with `size`.
    pub(crate) fn start(&self, size: Size) {
        self.size.set(Some(size));
    }

    /// Whether the grid is to be fitted once the window shows.
    pub(crate) fn waits(&self) -> bool {
        self.waits.get()
    }

    /// The wait [`Fit::Later`] asked for is over.
    pub(crate) fn waited(&self) {
        self.drags.waited();
    }

    /// What `size`, which fits the view at `now`, does. A window out of sight changes size as it leaves or joins a tab
    /// group, as on every switch of workspaces; its program hears only of the size it shows at.
    pub(crate) fn fit(
        &self,
        size: Size,
        now: Instant,
        out_of_sight: impl FnOnce() -> bool,
        dragging: impl FnOnce() -> bool,
    ) -> Fit {
        if self.size.get() == Some(size) {
            self.waits.set(false);
            return Fit::Keep;
        }
        let waits = self.size.get().is_some() && out_of_sight();
        self.waits.set(waits);
        if waits {
            return Fit::Keep;
        }
        match self.drags.ask(now, if dragging() { DRAG_GAP } else { Duration::ZERO }) {
            Due::Now => Fit::Take {
                first: self.size.replace(Some(size)).is_none(),
            },
            Due::After(wait) => Fit::Later(wait),
            Due::Pending => Fit::Keep,
        }
    }
}

/// The lines of the grid when `fit` fit the view: after the program `exited`, one less, for the line that says so.
pub(crate) fn lines(fit: u16, exited: bool) -> u16 {
    if exited { fit.saturating_sub(1).max(1) } else { fit }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(columns: u16) -> Size {
        Size {
            columns,
            lines: 24,
            cell_width: 8,
            cell_height: 16,
        }
    }

    #[test]
    fn a_dragged_size_reaches_the_grid_at_most_every_gap_and_any_other_at_once() {
        let grid = GridSize::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        let fit = |columns, after, dragging: bool| grid.fit(size(columns), now + ms(after), || false, || dragging);
        assert_eq!(fit(80, 0, true), Fit::Take { first: true });
        assert_eq!(fit(81, 30, true), Fit::Later(ms(70)));
        assert_eq!(fit(82, 60, true), Fit::Keep);
        assert_eq!(grid.get(), Some(size(80)), "the program heard of no size between");
        grid.waited();
        assert_eq!(fit(82, 100, true), Fit::Take { first: false });
        assert_eq!(
            fit(83, 110, false),
            Fit::Take { first: false },
            "not dragged, it fits at once"
        );
    }

    #[test]
    fn a_window_out_of_sight_keeps_its_grid_until_it_shows() {
        let grid = GridSize::default();
        let now = Instant::now();
        let hidden = || true;
        let still = || false;
        assert_eq!(
            grid.fit(size(80), now, hidden, still),
            Fit::Take { first: true },
            "a new grid needs a size at once"
        );
        assert_eq!(grid.fit(size(90), now, hidden, still), Fit::Keep);
        assert!(grid.waits());
        assert_eq!(grid.fit(size(80), now, hidden, still), Fit::Keep, "back to its size");
        assert!(!grid.waits());
        assert_eq!(grid.fit(size(90), now, hidden, still), Fit::Keep);
        assert_eq!(grid.fit(size(90), now, || false, still), Fit::Take { first: false });
        assert!(!grid.waits());
    }

    #[test]
    fn an_ended_program_keeps_a_line_free() {
        assert_eq!(lines(24, false), 24);
        assert_eq!(lines(24, true), 23);
        assert_eq!(lines(1, true), 1);
    }
}
