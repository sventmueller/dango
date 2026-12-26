//! The blockwise shifting of tokens and diagnostics (E329) against the per-item shifting it replaced, kept here as the
//! reference, over generated edit sequences (E333).

use ide_core::testing::Dice;
use ide_document::{Document, Edit};

use super::*;
use crate::held::blocks::BLOCK;
use crate::held::blocks::generated::{any, apart, dice, document, edit, painted};

/// The tokens, marks and edited stretch as the per-item shifting kept them.
#[derive(Default)]
struct Reference {
    tokens: Vec<Painted>,
    marks: Vec<Mark>,
    edited: Option<Range<usize>>,
}

/// The per-item shifting of tokens and marks that the blockwise one replaced.
fn reference_shift(reference: &mut Reference, change: &Change) {
    let old = &change.utf16;
    let (removed, added) = (old.end - old.start, change.text_utf16);
    let marks = &mut reference.marks;
    let behind = marks.partition_point(|m| m.range.start < old.end);
    for mark in &mut marks[..behind] {
        follow(&mut mark.range, change);
    }
    for mark in &mut marks[behind..] {
        if mark.range.end > old.start {
            mark.range = mark.range.start - removed + added..mark.range.end - removed + added;
        }
    }
    let moved = reference.edited.take().map(|mut range| {
        follow(&mut range, change);
        range
    });
    let mut edited = union(moved, old.start..old.start + added);
    let tokens = &mut reference.tokens;
    let first = tokens.partition_point(|p| p.range.end <= old.start);
    let behind = first + tokens[first..].partition_point(|p| p.range.start < old.end);
    for painted in tokens.drain(first..behind) {
        let mut range = painted.range;
        follow(&mut range, change);
        edited = union(Some(edited), range);
    }
    for painted in &mut tokens[first..] {
        painted.range = painted.range.start - removed + added..painted.range.end - removed + added;
    }
    reference.edited = Some(edited);
}

fn mark_at(range: Range<usize>, severity: Severity) -> Mark {
    Mark {
        range,
        severity,
        message: String::new(),
        diagnostic: Diagnostic::default(),
        source: 1,
    }
}

/// Marks over `length` ordered as the view keeps them, many of them overlapping.
fn marks(dice: &mut Dice, length: usize, count: usize) -> Vec<Mark> {
    let severities = [Severity::Hint, Severity::Info, Severity::Warning, Severity::Error];
    let mut marks: Vec<Mark> = any(dice, length, count)
        .into_iter()
        .map(|range| mark_at(range, severities[dice.below(4)]))
        .collect();
    sort_marks(&mut marks);
    marks
}

fn assert_same(state: &ViewState, reference: &Reference, at: &str) {
    let tokens: Vec<Painted> = state.tokens.iter().map(|p| p.resolved()).collect();
    assert_eq!(tokens, reference.tokens, "tokens {at}");
    let marks: Vec<Mark> = state.marks.iter().map(|m| m.resolved()).collect();
    assert_eq!(marks, reference.marks, "marks {at}");
    assert_eq!(state.repaint.edited, reference.edited, "edited stretch {at}");
}

#[test]
fn tokens_and_diagnostics_move_through_generated_edits_as_one_by_one() {
    for seed in 0..60 {
        let mut dice = dice(seed);
        let mut document = document(&mut dice, 150);
        let length = document.text().len_utf16();
        let tokens: Vec<Painted> = apart(&mut dice, length).into_iter().map(painted).collect();
        let marks = marks(&mut dice, length, 400);
        let mut reference = Reference {
            tokens: tokens.clone(),
            marks: marks.clone(),
            edited: None,
        };
        let mut state = ViewState {
            tokens: tokens.into(),
            marks: marks.into(),
            ..ViewState::default()
        };
        for step in 0..80 {
            let change = edit(&mut document, &mut dice);
            shift(&mut state, &change);
            reference_shift(&mut reference, &change);
            assert_same(&state, &reference, &format!("seed {seed}, step {step}, {change:?}"));
        }
    }
}

#[test]
fn diagnostics_converted_meanwhile_follow_the_edits_as_one_by_one() {
    for seed in 0..40 {
        let mut dice = dice(seed);
        let mut document = document(&mut dice, 100);
        let marks = marks(&mut dice, document.text().len_utf16(), 300);
        let mut reference = Reference {
            marks: marks.clone(),
            ..Reference::default()
        };
        let mut blocks = Blocks::from(marks);
        for _ in 0..50 {
            let change = edit(&mut document, &mut dice);
            shift_marks(&mut blocks, &change);
            reference_shift(&mut reference, &change);
        }
        assert_eq!(blocks.into_vec(), reference.marks, "seed {seed}");
    }
}

#[test]
fn typing_at_the_start_of_a_long_file_moves_blocks_not_every_token_and_diagnostic() {
    let count = 20_000;
    let mut document = Document::untitled(&"abcd\n".repeat(count));
    let tokens: Vec<Painted> = (0..count).map(|i| painted(i * 5..i * 5 + 3)).collect();
    let marks: Vec<Mark> = (0..count)
        .map(|i| mark_at(i * 5 + 1..i * 5 + 2, Severity::Error))
        .collect();
    let mut reference = Reference {
        tokens: tokens.clone(),
        marks: marks.clone(),
        edited: None,
    };
    let mut state = ViewState {
        tokens: tokens.into(),
        marks: marks.into(),
        ..ViewState::default()
    };
    for text in ["x", "\n", "", "ab"] {
        let change = document
            .apply(Edit {
                range_utf16: 0..usize::from(text.is_empty()),
                text: text.into(),
            })
            .unwrap();
        shift(&mut state, &change);
        reference_shift(&mut reference, &change);
    }
    assert_same(&state, &reference, "after typing at the start");
    assert!(state.tokens.block_count() >= count / BLOCK);
    assert!(
        state.tokens.touched() <= 4 * BLOCK,
        "{} tokens moved one by one",
        state.tokens.touched()
    );
    assert!(
        state.marks.touched() <= 4 * BLOCK,
        "{} diagnostics moved one by one",
        state.marks.touched()
    );
}
