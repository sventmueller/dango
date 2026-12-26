//! Where the panel of a rewriting goes over the text: below its passage or above it, always whole within the text on
//! screen, whatever is scrolled. Heights and tops count from the top of the text on screen, downwards.

use std::ops::Range;

/// Room between the passage and the panel.
const GAP: f64 = 4.0;
/// Room the panel keeps to the edges of the text on screen.
pub(crate) const MARGIN: f64 = 8.0;
/// Room below the passage that always is enough for the panel to go there.
const ENOUGH: f64 = 320.0;
/// The widest the panel gets.
const WIDEST: f64 = 760.0;
/// The tallest and the least the proposal shows before it scrolls.
const TALLEST: f64 = 280.0;
const LEAST: f64 = 48.0;

/// On which side of its passage the panel is, for as long as it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Below,
    Above,
}

impl Side {
    /// The side with room for the panel of a passage from top to bottom `passage` in a text on screen of `height`.
    pub(crate) fn of(passage: &Range<f64>, height: f64) -> Side {
        let below = height - passage.end;
        if below >= ENOUGH || below >= passage.start {
            Side::Below
        } else {
            Side::Above
        }
    }
}

/// The top of a panel `panel` high on `side` of `passage`, which may lie outside the text on screen of `height`.
pub(crate) fn top(side: Side, passage: &Range<f64>, panel: f64, height: f64) -> f64 {
    let beside = match side {
        Side::Below => passage.end + GAP,
        Side::Above => passage.start - GAP - panel,
    };
    beside.min(height - panel - MARGIN).max(MARGIN)
}

/// The width of the panel over a text on screen of `width`.
pub(crate) fn width(width: f64) -> f64 {
    (width - 2.0 * MARGIN).clamp(1.0, WIDEST)
}

/// How much of a proposal `wanted` high shows in a text on screen of `height`, of which the rest of the panel takes
/// `rest`.
pub(crate) fn proposal(wanted: f64, rest: f64, height: f64) -> f64 {
    let room = (height - rest - 2.0 * MARGIN).clamp(LEAST, TALLEST);
    wanted.min(room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_goes_below_its_passage_and_above_it_near_the_end_of_the_window() {
        assert_eq!(Side::of(&(100.0..160.0), 800.0), Side::Below);
        assert_eq!(top(Side::Below, &(100.0..160.0), 90.0, 800.0), 164.0);
        assert_eq!(Side::of(&(700.0..760.0), 800.0), Side::Above);
        assert_eq!(top(Side::Above, &(700.0..760.0), 90.0, 800.0), 606.0);
        assert_eq!(Side::of(&(20.0..60.0), 200.0), Side::Below, "more room than above");
    }

    #[test]
    fn it_stays_whole_on_screen_while_the_passage_scrolls_away() {
        let above = f64::NEG_INFINITY..f64::NEG_INFINITY;
        let below = f64::INFINITY..f64::INFINITY;
        for side in [Side::Below, Side::Above] {
            assert_eq!(top(side, &above, 90.0, 800.0), MARGIN);
            assert_eq!(top(side, &below, 90.0, 800.0), 800.0 - 90.0 - MARGIN);
        }
        let tall = f64::NEG_INFINITY..f64::INFINITY;
        assert_eq!(top(Side::Below, &tall, 90.0, 800.0), 800.0 - 90.0 - MARGIN);
        assert_eq!(
            top(Side::Below, &(10.0..20.0), 90.0, 60.0),
            MARGIN,
            "its top shows in any case"
        );
    }

    #[test]
    fn a_long_proposal_scrolls_within_what_the_window_leaves() {
        assert_eq!(proposal(60.0, 80.0, 800.0), 60.0);
        assert_eq!(proposal(900.0, 80.0, 800.0), TALLEST);
        assert_eq!(proposal(900.0, 80.0, 300.0), 300.0 - 80.0 - 2.0 * MARGIN);
        assert_eq!(proposal(900.0, 80.0, 100.0), LEAST);
        assert_eq!(width(2000.0), WIDEST);
        assert_eq!(width(300.0), 300.0 - 2.0 * MARGIN);
    }
}
