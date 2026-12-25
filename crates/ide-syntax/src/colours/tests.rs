use ide_document::{Document, Edit};
use ide_theme::Code;

use super::*;

fn span(start: u32, end: u32, code: Code) -> Span {
    Span { start, end, code }
}

/// The colours of `text`, whose first line is a keyword in columns 0..3 and a string in 4..8, and an edit of it.
fn edited(text: &str, range: Range<usize>, new: &str) -> Colours {
    let mut document = Document::untitled(text);
    let mut colours = Colours::default();
    colours.fit(document.text().line_count());
    let line: LineSpans = Some(vec![span(0, 3, Code::Keyword), span(4, 8, Code::String)].into());
    colours.set(0, vec![line; document.text().line_count()]);
    let change = document
        .apply(Edit {
            range_utf16: range,
            text: new.into(),
        })
        .expect("an edit");
    colours.edited(&change);
    colours
}

#[test]
fn typing_moves_what_follows_and_goes_on_in_the_colour_it_stands_in() {
    let colours = edited("let \"ab\"\n", 6..6, "xy");
    assert_eq!(
        colours.line(0).expect("colours"),
        [span(0, 3, Code::Keyword), span(4, 10, Code::String)]
    );
    let colours = edited("let \"ab\"\n", 3..3, "s");
    assert_eq!(
        colours.line(0).expect("colours"),
        [span(0, 4, Code::Keyword), span(5, 9, Code::String)]
    );
    let colours = edited("let \"ab\"\n", 3..3, " ");
    assert_eq!(
        colours.line(0).expect("colours"),
        [span(0, 3, Code::Keyword), span(5, 9, Code::String)]
    );
}

#[test]
fn a_line_break_splits_a_line_and_deleting_it_joins_the_two() {
    let colours = edited("let \"ab\"\nlet \"cd\"\n", 4..4, "\n  ");
    assert_eq!(colours.line(0).expect("colours"), [span(0, 3, Code::Keyword)]);
    assert_eq!(colours.line(1).expect("colours"), [span(2, 6, Code::String)]);
    assert_eq!(colours.line(2).expect("colours").len(), 2);
    let colours = edited("let \"ab\"\nlet \"cd\"\n", 8..13, "");
    assert_eq!(
        colours.line(0).expect("colours"),
        [span(0, 3, Code::Keyword), span(4, 12, Code::String)]
    );
    assert_eq!(colours.lines.len(), 2);
}

#[test]
fn only_lines_that_look_otherwise_count_as_changed() {
    let mut colours = Colours::default();
    colours.fit(5);
    let line: LineSpans = Some(vec![span(0, 1, Code::Number)].into());
    assert_eq!(
        colours.set(1, vec![line.clone(), line.clone(), None, line.clone()]),
        [1..3, 4..5]
    );
    let changed = colours.set(1, vec![line.clone(), None, None, line]);
    assert_eq!((changed.len(), changed[0].clone()), (1, 2..3));
}

#[test]
fn the_lines_on_screen_are_due_first_then_those_after_and_before_them() {
    let mut colours = Colours::default();
    colours.fit(3 * LINES_AT_ONCE);
    let visible = LINES_AT_ONCE..LINES_AT_ONCE + 10;
    let mut order = Vec::new();
    while let Some(lines) = colours.due(&visible) {
        colours.set(lines.start, vec![None; lines.len()]);
        order.push(lines);
    }
    let second = 2 * LINES_AT_ONCE + 10;
    assert_eq!(
        order,
        [
            visible.clone(),
            visible.end..second,
            second..3 * LINES_AT_ONCE,
            0..LINES_AT_ONCE
        ]
    );
    colours.stale(&(3..5));
    assert_eq!(colours.due(&visible), Some(3..5));
}

#[test]
fn lines_move_along_an_edit_before_them_and_grow_with_one_among_them() {
    let mut document = Document::untitled("a\nb\nc\nd\n");
    let change = document
        .apply(Edit {
            range_utf16: 2..2,
            text: "x\ny\n".into(),
        })
        .expect("an edit");
    assert_eq!(moved(&(2..4), &change), 4..6);
    assert_eq!(moved(&(0..1), &change), 0..1);
    assert_eq!(moved(&(1..2), &change), 1..4);
}
