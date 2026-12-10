use objc2_foundation::NSEdgeInsets;

use super::{Row, column_insets, lines_of, number_width};

fn row(line: usize) -> Row {
    Row {
        line,
        y: 0.0,
        height: 0.0,
    }
}

#[test]
fn the_lines_of_rows_run_from_the_first_rows_line_to_the_last_ones() {
    let first = [row(3), row(4)];
    let second = [row(9)];
    let empty: [Row; 0] = [];
    assert_eq!(lines_of(&[&first[..], &empty[..], &second[..]]), 2..9);
    assert_eq!(lines_of(&[&second[..], &first[..]]), 2..9, "whichever comes first");
}

#[test]
fn no_rows_hold_no_lines() {
    let empty: [Row; 0] = [];
    assert_eq!(lines_of(&[]), 0..0);
    assert_eq!(lines_of(&[&empty[..]]), 0..0);
}

#[test]
fn a_number_is_as_wide_as_its_digits() {
    let digits = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
    assert!((number_width(0, &digits) - 1.0).abs() < f64::EPSILON);
    assert!((number_width(109, &digits) - 13.0).abs() < f64::EPSILON);
    assert!((number_width(7, &digits) - 8.0).abs() < f64::EPSILON);
}

fn insets(top: f64, left: f64, bottom: f64, right: f64) -> NSEdgeInsets {
    NSEdgeInsets {
        top,
        left,
        bottom,
        right,
    }
}

#[test]
fn the_column_scrolls_as_far_above_the_text_as_the_find_bar_lets_the_text() {
    let none = insets(0.0, 0.0, 0.0, 0.0);
    assert_eq!(column_insets(none, 0.0), none, "no find bar");
    assert_eq!(column_insets(none, 120.0), none, "scrolled into the text");
    assert_eq!(
        column_insets(insets(32.0, 0.0, 0.0, 0.0), -32.0),
        insets(32.0, 0.0, 0.0, 0.0),
        "the find bar's room above the text's top"
    );
    assert_eq!(
        column_insets(insets(32.0, 0.0, 0.0, 0.0), 80.0),
        insets(32.0, 0.0, 0.0, 0.0),
        "the find bar's room while scrolled into the text"
    );
    assert_eq!(
        column_insets(none, -32.0),
        insets(32.0, 0.0, 0.0, 0.0),
        "scrolled above the top before the text's clip view reports its inset"
    );
    assert_eq!(
        column_insets(insets(10.0, 4.0, 6.0, 4.0), 0.0),
        insets(10.0, 0.0, 6.0, 0.0),
        "the column is not inset across"
    );
}
