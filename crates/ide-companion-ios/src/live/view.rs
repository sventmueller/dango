//! What part of a terminal's screen is in view: the text size it is drawn at, its first row and column, and what a
//! finger that moves it comes to; `canvas` draws it and `controller` hands the swipes on.

/// The least text size Apple allows on an iPhone; a screen wider than the view at this size scrolls sideways.
pub(super) const LEAST: f64 = 11.0;
/// The room to swipe in for a program that scrolls itself, whose movement alone counts.
const ENDLESS: f64 = 100_000.0;
/// The rows below the cursor that stay in view with it.
const BELOW_CURSOR: usize = 3;

/// The text size at which a screen `full` wide at size `own` fits into `width`.
pub(super) fn points(own: f64, full: f64, width: f64) -> f64 {
    if full <= width || width <= 0.0 {
        return own;
    }
    // Tenths keep the font from being made anew for every point a rotation moves the edge.
    ((own * width / full * 10.0).floor() / 10.0).max(LEAST)
}

/// `number` without its fraction, within what a terminal's size can be.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the type's range"
)]
pub(super) fn whole(number: f64) -> u16 {
    number.clamp(0.0, f64::from(u16::MAX)) as u16
}

/// The height of `rows` rows.
#[expect(clippy::cast_precision_loss, reason = "a terminal keeps far fewer rows")]
pub(super) fn height_of(rows: usize, cell: f64) -> f64 {
    rows as f64 * cell
}

/// Where the view stands on the screen.
#[derive(Debug, Default)]
pub(super) struct Window {
    /// The first row in view where the screen is taller than the view.
    top: usize,
    /// How far the view is scrolled sideways where the screen is wider than it.
    left: f64,
    /// The user scrolled to `top`, so the cursor does not move it.
    held: bool,
}

impl Window {
    pub(super) fn top(&self) -> usize {
        self.top
    }

    pub(super) fn left(&self) -> f64 {
        self.left
    }

    /// Takes in a screen of `rows` rows with the cursor in row `cursor`, of which `shown` fit, `beyond` points wider
    /// than the view.
    pub(super) fn fit(&mut self, rows: usize, cursor: Option<usize>, shown: usize, beyond: f64) {
        self.left = self.left.min(beyond.max(0.0));
        let below = rows.saturating_sub(shown);
        self.top = match cursor {
            _ if self.held => self.top.min(below),
            Some(line) => below.min((line + BELOW_CURSOR).saturating_sub(shown).max(self.top.min(line))),
            None => below,
        };
    }

    /// Scrolls sideways to `left` on a screen `beyond` points wider than the view; whether that moved it.
    pub(super) fn slide(&mut self, left: f64, beyond: f64) -> bool {
        let left = left.clamp(0.0, beyond.max(0.0));
        std::mem::replace(&mut self.left, left) != left
    }

    /// Shows the rows from `first` on, counted from the oldest of the `history` rows, or follows the end; how many
    /// rows of the history are in view then.
    pub(super) fn look(&mut self, first: Option<usize>, history: usize) -> usize {
        self.held = first.is_some();
        let first = first.unwrap_or(history);
        if self.held {
            self.top = first.saturating_sub(history);
        }
        history.saturating_sub(first)
    }

    /// The line and column at `point` on a screen of `rows` and `columns` with cells of size `cell`.
    pub(super) fn at(&self, point: (f64, f64), cell: (f64, f64), rows: usize, columns: usize) -> (usize, usize) {
        let line = usize::from(whole(point.1 / cell.1)) + self.top;
        let column = usize::from(whole((point.0 + self.left) / cell.0));
        (line.min(rows.saturating_sub(1)), column.min(columns.saturating_sub(1)))
    }
}

/// How the scroll view over the terminal is set: its content's height and where it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Scroll {
    pub(super) height: f64,
    pub(super) offset: f64,
}

impl Scroll {
    /// For a program that scrolls itself: room to swipe both ways.
    pub(super) const FREE: Scroll = Scroll {
        height: ENDLESS,
        offset: ENDLESS / 2.0,
    };

    /// For `rows` rows with the history, of which the view, `room` high, shows `shown` from row `first` on.
    pub(super) fn over(rows: usize, shown: usize, first: usize, cell: f64, room: f64) -> Scroll {
        Scroll {
            height: height_of(rows, cell) + room - height_of(shown, cell),
            offset: height_of(first, cell),
        }
    }
}

/// What the swipes over the terminal came to.
#[derive(Debug)]
pub(super) struct Swipes {
    /// The end stays in view.
    following: bool,
    /// Up to where a swipe reached a program that scrolls itself.
    reached: f64,
}

impl Swipes {
    pub(super) fn new() -> Swipes {
        Swipes {
            following: true,
            reached: 0.0,
        }
    }

    /// The scroll view stands at `offset` without a finger having moved it.
    pub(super) fn placed(&mut self, offset: f64) {
        self.reached = offset;
    }

    /// Keeps the end in view from now on; whether it was not.
    pub(super) fn follow(&mut self) -> bool {
        !std::mem::replace(&mut self.following, true)
    }

    /// The lines a program that scrolls itself is to turn after a swipe to `offset`, up above zero.
    pub(super) fn turn(&mut self, offset: f64, cell: f64) -> i32 {
        let moved = self.reached - offset;
        let lines = i32::from(whole(moved.abs() / cell));
        if lines == 0 {
            return 0;
        }
        let lines = if moved > 0.0 { lines } else { -lines };
        self.reached -= f64::from(lines) * cell;
        lines
    }

    /// The row a swipe to `offset` brings to the top, `None` at the end, `last`, which is followed from there on.
    pub(super) fn look(&mut self, offset: f64, last: f64, cell: f64) -> Option<usize> {
        self.following = offset >= last - cell;
        (!self.following).then(|| usize::from(whole((offset / cell).round())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_screen_gets_smaller_text_down_to_the_least_apple_allows() {
        assert_eq!(points(13.0, 300.0, 390.0), 13.0);
        assert_eq!(points(13.0, 400.0, 390.0), 12.6);
        assert_eq!(points(13.0, 900.0, 390.0), LEAST);
        assert_eq!(points(13.0, 900.0, 0.0), 13.0, "before the view has a size");
        assert_eq!((whole(-3.0), whole(2.9), whole(1e9)), (0, 2, u16::MAX));
    }

    #[test]
    fn the_cursor_stays_in_view_unless_the_user_scrolled() {
        let mut window = Window::default();
        window.fit(40, Some(5), 20, 0.0);
        assert_eq!(window.top(), 0);
        window.fit(40, Some(25), 20, 0.0);
        assert_eq!(window.top(), 8, "three rows below the cursor stay in view");
        window.fit(40, Some(22), 20, 0.0);
        assert_eq!(window.top(), 8, "it does not jump back while the cursor is in view");
        window.fit(40, None, 20, 0.0);
        assert_eq!(window.top(), 20, "without a cursor the end shows");

        assert_eq!(window.look(Some(103), 100), 0);
        window.fit(40, Some(39), 20, 0.0);
        assert_eq!(window.top(), 3, "the user's place holds");
        assert_eq!(window.look(None, 100), 0);
        window.fit(40, Some(39), 20, 0.0);
        assert_eq!(window.top(), 20);
    }

    #[test]
    fn a_look_into_the_history_counts_from_its_oldest_row() {
        let mut window = Window::default();
        assert_eq!(window.look(Some(0), 100), 100);
        assert_eq!(window.look(Some(70), 100), 30);
        assert_eq!(window.top(), 0);
    }

    #[test]
    fn sideways_the_view_stays_on_the_screen() {
        let mut window = Window::default();
        assert!(window.slide(500.0, 60.0));
        assert_eq!(window.left(), 60.0);
        assert!(!window.slide(80.0, 60.0));
        assert!(window.slide(-5.0, 60.0));
        window.slide(60.0, 60.0);
        window.fit(24, Some(0), 24, 10.0);
        assert_eq!(window.left(), 10.0, "smaller text leaves less beyond the edge");
        window.fit(24, Some(0), 24, -30.0);
        assert_eq!(window.left(), 0.0);
        assert!(!window.slide(20.0, -30.0), "a screen that fits does not move");
    }

    #[test]
    fn a_tap_hits_the_cell_under_the_finger_and_never_one_beyond_the_screen() {
        let mut window = Window::default();
        window.slide(16.0, 100.0);
        window.look(Some(4), 0);
        assert_eq!(window.at((8.0, 30.0), (8.0, 15.0), 40, 80), (6, 3));
        assert_eq!(window.at((9999.0, 9999.0), (8.0, 15.0), 40, 80), (39, 79));
        assert_eq!(window.at((-50.0, -50.0), (8.0, 15.0), 40, 80), (4, 0));
    }

    #[test]
    fn a_swipe_turns_whole_lines_and_keeps_what_is_left_of_one() {
        let mut swipes = Swipes::new();
        swipes.placed(Scroll::FREE.offset);
        let start = Scroll::FREE.offset;
        assert_eq!(swipes.turn(start - 9.0, 10.0), 0);
        assert_eq!(swipes.turn(start - 25.0, 10.0), 2);
        assert_eq!(swipes.turn(start - 31.0, 10.0), 1);
        assert_eq!(swipes.turn(start, 10.0), -3);
        assert_eq!(swipes.turn(start, 10.0), 0);
    }

    #[test]
    fn the_end_is_followed_until_the_user_scrolls_up_and_again_once_back() {
        let scroll = Scroll::over(124, 24, 100, 10.0, 245.0);
        assert_eq!(
            scroll,
            Scroll {
                height: 1245.0,
                offset: 1000.0
            }
        );
        let last = scroll.height - 245.0;
        let mut swipes = Swipes::new();
        assert!(!swipes.follow());
        assert_eq!(swipes.look(500.0, last, 10.0), Some(50));
        assert_eq!(swipes.look(last - 4.0, last, 10.0), None);
        assert!(!swipes.follow());
        swipes.look(0.0, last, 10.0);
        assert!(swipes.follow(), "typing goes back to the end");
        assert!(!swipes.follow());
    }
}
