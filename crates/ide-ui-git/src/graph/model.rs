//! The geometry of the commit graph and of a row's selection, in points along the row and without AppKit.

/// The centre of `lane` across a row `width` wide, with lanes `lane_width` apart, counted from the trailing edge in a
/// right-to-left layout.
pub(crate) fn lane_x(lane: usize, lane_width: f64, width: f64, rtl: bool) -> f64 {
    let along = lane as f64 * lane_width + lane_width / 2.0;
    if rtl { width - along } else { along }
}

/// The horizontal span of a row's selection, as start and end: from the end of the graph's `lanes`, or in a row
/// without them from `inset` or just before the first of its `cells` (start and width), whichever is nearer the
/// edge, to `inset` before the far edge; `None` when nothing is left.
pub(crate) fn selection_span(
    (x, width): (f64, f64),
    cells: impl IntoIterator<Item = (f64, f64)>,
    lanes: Option<(f64, f64)>,
    (inset, margin): (f64, f64),
    rtl: bool,
) -> Option<(f64, f64)> {
    let (mut start, mut end) = (x + inset, x + width - inset);
    for (cell_x, cell_width) in cells {
        if rtl {
            end = end.max(cell_x + cell_width + margin);
        } else {
            start = start.min(cell_x - margin);
        }
    }
    let (start, end) = (start.max(x), end.min(x + width));
    // The dot's lane ends a little past the dot, so the selection may start just inside the lanes.
    let (left, right) = match lanes {
        Some((lanes_x, _)) if rtl => (start, lanes_x + 1.0),
        Some((lanes_x, lanes_width)) => (lanes_x + lanes_width - 1.0, end),
        None => (start, end),
    };
    (right > left).then_some((left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: (f64, f64) = (0.0, 300.0);
    const INSETS: (f64, f64) = (10.0, 4.0);

    #[test]
    fn lanes_run_from_the_leading_edge_in_either_direction() {
        assert!((lane_x(0, 12.0, 100.0, false) - 6.0).abs() < f64::EPSILON);
        assert!((lane_x(2, 12.0, 100.0, false) - 30.0).abs() < f64::EPSILON);
        assert!((lane_x(0, 12.0, 100.0, true) - 94.0).abs() < f64::EPSILON);
        assert!((lane_x(2, 12.0, 100.0, true) - 70.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_plain_row_is_selected_between_the_insets() {
        assert_eq!(selection_span(ROW, [], None, INSETS, false), Some((10.0, 290.0)));
    }

    #[test]
    fn a_cell_nearer_the_edge_than_the_inset_moves_the_selection_out_but_not_past_the_row() {
        assert_eq!(
            selection_span(ROW, [(8.0, 100.0)], None, INSETS, false),
            Some((4.0, 290.0))
        );
        assert_eq!(
            selection_span(ROW, [(2.0, 100.0)], None, INSETS, false),
            Some((0.0, 290.0))
        );
        assert_eq!(
            selection_span(ROW, [(195.0, 100.0)], None, INSETS, true),
            Some((10.0, 299.0))
        );
    }

    #[test]
    fn the_selection_leaves_the_graph_lanes_visible() {
        assert_eq!(
            selection_span(ROW, [(40.0, 200.0)], Some((0.0, 36.0)), INSETS, false),
            Some((35.0, 290.0))
        );
        assert_eq!(
            selection_span(ROW, [], Some((264.0, 36.0)), INSETS, true),
            Some((10.0, 265.0))
        );
    }

    #[test]
    fn lanes_as_wide_as_the_row_leave_no_selection() {
        assert_eq!(selection_span(ROW, [], Some((0.0, 300.0)), INSETS, false), None);
    }
}
