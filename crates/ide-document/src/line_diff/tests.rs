use proptest::prelude::*;

use super::*;
use crate::{Document, Edit};

fn hunk(old: Range<usize>, new: Range<usize>) -> LineHunk {
    LineHunk { old, new }
}

#[test]
fn changed_added_and_removed_lines_make_their_hunks() {
    let old = Text::new("a\nb\nc\nd\n");
    assert_eq!(
        line_hunks(&old, &Text::new("a\nB\nc\nnew\nd\n")),
        [hunk(1..2, 1..2), hunk(3..3, 3..4)]
    );
    assert_eq!(line_hunks(&old, &Text::new("a\nd\n")), [hunk(1..3, 1..1)]);
    assert_eq!(line_hunks(&old, &Text::new("a\nb\nc\n")), [hunk(3..4, 3..3)]);
    assert!(line_hunks(&old, &old).is_empty());
}

#[test]
fn line_breaks_of_another_kind_are_no_change_and_a_missing_last_one_is() {
    let old = Text::new("a\nb\n");
    assert!(line_hunks(&old, &Text::new("a\r\nb\r\n")).is_empty());
    assert_eq!(line_hunks(&old, &Text::new("a\nb")), [hunk(1..2, 1..2)]);
    assert_eq!(line_total(&Text::new("")), 0);
    assert_eq!(line_total(&Text::new("a\nb")), 2);
    assert_eq!(line_total(&Text::new("a\r\nb\r")), 2);
}

#[test]
fn lines_longer_than_a_piece_of_the_rope_compare_whole() {
    let long = "é".repeat(3000);
    let old = Text::new(&format!("{long}\nx\n"));
    let new = Text::new(&format!("{long}\ny\n"));
    assert!(old.rope().chunks().count() > 2);
    assert_eq!(line_hunks(&old, &new), [hunk(1..2, 1..2)]);
    assert_eq!(line_bytes(&new, 1..2), long.len() + 1..long.len() + 3);
}

fn apply(document: &mut Document, touched: &mut Touched, range: Range<usize>, text: &str) {
    let change = document
        .apply(Edit {
            range_utf16: range,
            text: text.into(),
        })
        .unwrap();
    touched.note(&change);
}

#[test]
fn an_edit_far_from_the_hunks_compares_only_its_lines() {
    let head: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let old = Text::new(&head);
    let mut document = Document::untitled(&head.replace("line 10\n", "ten\n"));
    let previous = line_hunks(&old, document.text());
    let mut touched = Touched::default();
    let at = line_bytes(document.text(), 150..150).start;
    apply(&mut document, &mut touched, at..at, "new\n");
    assert_eq!(
        touched.back(151),
        (151, true),
        "the line after the edit is in the region"
    );
    assert_eq!(touched.back(5), (5, false));
    assert_eq!(touched.back(190), (189, false));
    let found = partial(&old, document.text(), &previous, &touched, true).expect("a small region");
    assert_eq!(found, [hunk(10..11, 10..11), hunk(150..150, 150..151)]);
    assert_eq!(found, line_hunks(&old, document.text()));
}

/// A text of distinct lines and the edits made to it: a new line, a line taken out, or a line rewritten, each with
/// lines no other has, so that the shortest way from one text to the other is the only one.
#[derive(Debug, Clone)]
enum LineEdit {
    Insert(usize),
    Remove(usize),
    Rewrite(usize),
}

fn line_edit() -> impl Strategy<Value = LineEdit> {
    prop_oneof![
        any::<usize>().prop_map(LineEdit::Insert),
        any::<usize>().prop_map(LineEdit::Remove),
        any::<usize>().prop_map(LineEdit::Rewrite),
    ]
}

fn make(document: &mut Document, touched: &mut Touched, edit: &LineEdit, fresh: &mut usize) {
    *fresh += 1;
    let total = line_total(document.text());
    let text = document.text().clone();
    match *edit {
        LineEdit::Insert(at) => {
            let at = line_bytes(&text, 0..at % (total + 1)).end;
            apply(document, touched, at..at, &format!("fresh {fresh}\n"));
        }
        LineEdit::Remove(_) | LineEdit::Rewrite(_) if total == 0 => {}
        LineEdit::Remove(at) => apply(document, touched, line_bytes(&text, at % total..at % total + 1), ""),
        LineEdit::Rewrite(at) => {
            let line = at % total;
            let content = text.line_content(line).unwrap();
            apply(document, touched, content, &format!("rewritten {fresh}"));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Comparing again only around the edited lines finds the hunks a comparison of the whole texts finds (E367).
    #[test]
    fn the_partial_comparison_equals_the_whole_one(
        lines in 0usize..40,
        ended in any::<bool>(),
        rounds in proptest::collection::vec(proptest::collection::vec(line_edit(), 1..5), 1..6),
    ) {
        let mut head: String = (0..lines).map(|i| format!("line {i}\n")).collect();
        if !ended && head.ends_with('\n') {
            head.pop();
        }
        let old = Text::new(&head);
        let mut document = Document::untitled(&head);
        let mut previous = line_hunks(&old, document.text());
        let mut fresh = 0;
        for round in rounds {
            let mut touched = Touched::default();
            for edit in &round {
                make(&mut document, &mut touched, edit, &mut fresh);
            }
            let whole = line_hunks(&old, document.text());
            if let Some(found) = partial(&old, document.text(), &previous, &touched, false) {
                prop_assert_eq!(&found, &whole);
            }
            prop_assert_eq!(&rediff(&old, document.text(), &previous, &touched), &whole);
            previous = whole;
        }
    }
}
