use ide_document::{Document, Edit};

use super::*;

fn change(text: &str, range: Range<usize>, new: &str) -> Change {
    let mut document = Document::untitled(text);
    document
        .apply(Edit {
            range_utf16: range,
            text: new.into(),
        })
        .unwrap()
}

fn mark(source: u64, message: &str) -> Mark {
    Mark {
        range: 0..1,
        severity: Severity::Error,
        message: message.into(),
        diagnostic: Diagnostic::default(),
        source,
    }
}

#[test]
fn each_server_replaces_only_its_own_diagnostics() {
    let both = replaced(vec![mark(1, "main old")], 2, vec![mark(2, "eslint")]);
    let after = replaced(both, 1, vec![mark(1, "main new")]);
    let mut messages: Vec<_> = after.iter().map(|m| m.message.as_str()).collect();
    messages.sort_unstable();
    assert_eq!(messages, ["eslint", "main new"]);
    let cleared = replaced(after, 2, Vec::new());
    assert_eq!(cleared.len(), 1);
}

#[test]
fn a_server_sending_its_marks_again_changes_nothing_while_another_or_a_new_one_does() {
    let old = vec![mark(1, "a"), mark(2, "other"), mark(1, "b")];
    assert!(same_marks(&old, 1, &[mark(1, "a"), mark(1, "b")]));
    assert!(same_marks(&old, 3, &[]));
    assert!(!same_marks(&old, 1, &[mark(1, "a")]));
    assert!(!same_marks(&old, 1, &[mark(1, "a"), mark(1, "b"), mark(1, "c")]));
    assert!(!same_marks(&old, 2, &[mark(2, "changed")]));
}

#[test]
fn ranges_follow_edits_before_and_after_them_and_note_edits_inside() {
    let text = "0123456789";
    let mut after = 5..7;
    assert!(follow(&mut after, &change(text, 1..2, "abc")));
    assert_eq!(after, 7..9);
    let mut before = 1..3;
    assert!(
        follow(&mut before, &change(text, 3..3, "x")),
        "typing right after a range leaves it"
    );
    assert_eq!(before, 1..3);
    let mut inside = 2..6;
    assert!(!follow(&mut inside, &change(text, 3..4, "")));
    assert_eq!(inside, 2..5);
    let mut covered = 4..5;
    assert!(!follow(&mut covered, &change(text, 2..8, "zz")));
    assert_eq!(covered, 2..4);
}

fn painted(range: Range<usize>) -> Painted {
    Painted {
        range,
        token: Code::Type,
    }
}

#[test]
fn the_tokens_of_a_stretch_are_found_by_place() {
    let tokens: Vec<Painted> = [0..2, 4..6, 8..12, 14..15].into_iter().map(painted).collect();
    let found = |range: Range<usize>| -> Vec<Range<usize>> {
        overlapping(&tokens, &range).iter().map(|p| p.range.clone()).collect()
    };
    assert_eq!(found(5..9), [4..6, 8..12]);
    assert_eq!(found(6..8), Vec::<Range<usize>>::new());
    assert_eq!(found(10..20), [8..12, 14..15]);
    assert_eq!(found(0..1), [painted(0..2).range]);
    assert_eq!(found(15..30), Vec::<Range<usize>>::new());
}

#[test]
fn an_edit_marks_its_text_and_the_tokens_it_took_for_painting_again() {
    let mut state = ViewState {
        tokens: [0..2, 4..6, 8..10].into_iter().map(painted).collect::<Vec<_>>().into(),
        ..ViewState::default()
    };
    shift(&mut state, &change("0123456789", 5..5, "ab"));
    let kept: Vec<Range<usize>> = state.tokens.iter().map(|p| p.range()).collect();
    assert_eq!(kept, [0..2, 10..12]);
    assert_eq!(
        state.repaint.edited,
        Some(4..8),
        "the inserted text and the token it split"
    );
    shift(&mut state, &change("01234ab56789", 0..1, ""));
    assert_eq!(
        state.repaint.edited,
        Some(0..7),
        "the earlier stretch moves with the text"
    );
}

#[test]
fn shifting_by_place_moves_marks_and_tokens_as_following_each_one_does() {
    let text = "0123456789012345678901234567890123456789";
    let tokens = [0..2, 3..3, 4..6, 8..12, 14..15, 20..26, 30..31];
    let marks = [0..4, 2..3, 5..5, 5..9, 10..30, 12..13, 20..20, 33..39];
    for start in 0..text.len() {
        for end in start..(start + 6).min(text.len()) {
            for new in ["", "x", "abc"] {
                let edit = change(text, start..end, new);
                let mut state = ViewState {
                    tokens: tokens.iter().cloned().map(painted).collect::<Vec<_>>().into(),
                    marks: marks
                        .iter()
                        .map(|range| Mark {
                            range: range.clone(),
                            ..mark(1, "")
                        })
                        .collect::<Vec<_>>()
                        .into(),
                    ..ViewState::default()
                };
                shift(&mut state, &edit);
                let mut expected_tokens = tokens.to_vec();
                expected_tokens.retain_mut(|range| follow(range, &edit));
                let mut expected_marks = marks.to_vec();
                for range in &mut expected_marks {
                    follow(range, &edit);
                }
                let got_tokens: Vec<_> = state.tokens.iter().map(|p| p.range()).collect();
                let got_marks: Vec<_> = state.marks.iter().map(|m| m.range()).collect();
                assert_eq!(got_tokens, expected_tokens, "tokens after {start}..{end} → {new:?}");
                assert_eq!(got_marks, expected_marks, "marks after {start}..{end} → {new:?}");
            }
        }
    }
}

#[test]
fn the_lines_of_the_diagnostics_outlast_an_edit_within_a_line_but_not_a_new_line() {
    let found = || Some((ide_document::Revision::FIRST, Rc::new(LineMarks::new())));
    let mut state = ViewState {
        line_marks: found(),
        ..ViewState::default()
    };
    let typed = change("ab\ncd\n", 1..1, "x");
    shift(&mut state, &typed);
    assert_eq!(state.line_marks.as_ref().map(|(seen, _)| *seen), Some(typed.revision));
    state.line_marks = found();
    shift(&mut state, &change("ab\ncd\n", 1..1, "\n"));
    assert!(state.line_marks.is_none());
}

#[test]
fn new_tokens_repaint_only_the_stretch_on_screen_whose_colours_changed() {
    let old: Vec<Painted> = [0..2, 4..6, 8..10, 12..14, 30..32].into_iter().map(painted).collect();
    assert_eq!(changed_within(&old, &old, &(0..20)), None);
    let mut new = old.clone();
    new[2].token = Code::Function;
    assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..10));
    new.insert(3, painted(11..12));
    assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..12));
    assert_eq!(changed_within(&old, &new, &(0..9)), Some(8..9), "cut to the screen");
    new[5].range = 30..33;
    assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..12), "off screen");
    assert_eq!(changed_within(&old, &[], &(0..20)), Some(0..14));
}

#[test]
fn token_types_map_to_the_palette_where_the_lexer_cannot_tell() {
    assert_eq!(token_of("struct", true), Some(Code::Type));
    assert_eq!(token_of("function", true), Some(Code::Function));
    assert_eq!(token_of("variable", true), Some(Code::Variable));
    assert_eq!(token_of("keyword", true), None);
    assert_eq!(
        token_of("keyword", false),
        Some(Code::Keyword),
        "a language the lexer does not know"
    );
    assert_eq!(token_of("string", false), Some(Code::String));
    assert_eq!(token_of("variable", false), Some(Code::Variable));
}
