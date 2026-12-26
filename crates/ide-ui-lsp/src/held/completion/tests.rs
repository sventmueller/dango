use ide_document::{Document, Edit};

use super::*;

fn place(document: &Document, at: usize) -> Place {
    Place {
        revision: document.revision(),
        at,
        length: 0,
    }
}

fn edit(document: &mut Document, range: Range<usize>, text: &str) -> Change {
    document
        .apply(Edit {
            range_utf16: range,
            text: text.into(),
        })
        .unwrap()
}

/// How the caret stands after `text` replaced `range` of `foo.\nend`, asked about behind the dot.
fn after(range: Range<usize>, text: &str) -> Stand {
    let mut document = Document::untitled("foo.\nend");
    let asked = place(&document, 4);
    let change = edit(&mut document, range, text);
    stand(asked, place(&document, change.new_utf16().end), |range| {
        document.text().to_string()[range].to_string()
    })
}

#[test]
fn a_late_answer_shows_while_only_the_word_was_typed_on() {
    assert_eq!(after(4..4, "b"), Stand::Here);
    assert_eq!(after(4..4, "bar_1"), Stand::Here);
    assert_eq!(after(4..4, "-"), Stand::Punctuated("-".into()));
    assert_eq!(after(4..4, "ba("), Stand::Punctuated("ba(".into()));
}

#[test]
fn a_late_answer_does_not_show_after_return_a_deleted_trigger_or_a_long_insertion() {
    assert_eq!(after(4..4, "\n    "), Stand::Gone);
    assert_eq!(after(3..4, ""), Stand::Gone);
    assert_eq!(after(4..4, &"x".repeat(TYPED_MOST + 1)), Stand::Gone);
}

#[test]
fn a_moved_cursor_or_a_new_selection_gives_the_request_up() {
    let mut document = Document::untitled("foo.bar");
    let asked = place(&document, 4);
    let dash = |_: Range<usize>| String::from("-");
    assert_eq!(stand(asked, asked, dash), Stand::Here);
    assert_eq!(stand(asked, place(&document, 0), dash), Stand::Gone);
    assert_eq!(
        stand(asked, place(&document, 7), dash),
        Stand::Gone,
        "to the end of the word"
    );
    assert_eq!(stand(asked, Place { length: 2, ..asked }, dash), Stand::Gone);
    let selected = Place { length: 3, ..asked };
    assert_eq!(stand(selected, selected, dash), Stand::Here, "asked about a selection");
    edit(&mut document, 7..7, "x");
    let widened = Place {
        length: 1,
        ..place(&document, 4)
    };
    assert_eq!(stand(asked, widened, |_| String::new()), Stand::Gone);
}

#[test]
fn a_new_request_cancels_every_server_of_the_one_before_and_closing_those_of_the_last() {
    let document = Document::untitled("foo.");
    let waiting = RefCell::new(None);
    let cancelled = RefCell::new(Vec::new());
    let cancel = |ticket: &u32| cancelled.borrow_mut().push(*ticket);
    let request = |tickets: Vec<u32>| {
        Some(Waiting {
            view: EditorSerial::default(),
            place: place(&document, 4),
            tickets,
        })
    };
    supersede(&waiting, request(vec![1, 2]), cancel);
    assert!(cancelled.borrow().is_empty());
    supersede(&waiting, request(vec![3]), cancel);
    assert_eq!(*cancelled.borrow(), [1, 2]);
    supersede(&waiting, None, cancel);
    supersede(&waiting, None, cancel);
    assert_eq!(*cancelled.borrow(), [1, 2, 3], "each only once");
}

/// A snippet `f(a, b)` inserted at 4 of `let f(a, b);`, with `b` still to visit.
fn session() -> (Document, Session) {
    let session = Session {
        stops: vec![vec![9..10]],
        within: 4..11,
    };
    (Document::untitled("let f(a, b);"), session)
}

#[test]
fn a_snippet_ends_once_the_selection_lies_outside_it() {
    let (_, session) = session();
    assert!(session.holds(&(6..7)));
    assert!(session.holds(&(4..4)));
    assert!(session.holds(&(11..11)), "its last position is inside");
    assert!(!session.holds(&(12..12)));
    assert!(!session.holds(&(0..0)));
    assert!(!session.holds(&(9..12)), "a selection that reaches out of it");
}

#[test]
fn a_snippet_keeps_what_is_typed_at_its_ends_and_moves_with_edits_before_it() {
    let (mut document, mut session) = session();
    session.shift(&edit(&mut document, 11..11, "?"));
    assert_eq!(session.within, 4..12);
    session.shift(&edit(&mut document, 6..7, "long"));
    assert_eq!((session.within.clone(), session.stops[0][0].clone()), (4..15, 12..13));
    session.shift(&edit(&mut document, 0..0, "\n"));
    assert_eq!((session.within.clone(), session.stops[0][0].clone()), (5..16, 13..14));
    session.shift(&edit(&mut document, 17..17, "x"));
    assert_eq!(session.within, 5..16, "behind it");
}
