use ide_document::{Document, Edit};

use super::*;
use crate::decorate::blocks::BLOCK;
use crate::decorate::blocks::generated::{Dice, any, document, edit};

fn crumb(range: Range<usize>, name: String) -> Crumb {
    Crumb {
        head: range.start..(range.start + 3).min(range.end),
        range,
        name,
    }
}

/// The symbols with each one shifted by itself, which the shift by blocks must match (E329).
fn reference_shift(crumbs: &mut [Crumb], change: &Change) {
    for crumb in crumbs {
        super::super::decorate::follow(&mut crumb.range, change);
        super::super::decorate::follow(&mut crumb.head, change);
    }
}

fn places(state: &ViewState) -> Vec<(Range<usize>, Range<usize>, String)> {
    state
        .crumbs
        .iter()
        .map(|c| (c.range(), c.at(&c.item.head), c.item.name.clone()))
        .collect()
}

fn reference_places(crumbs: &[Crumb]) -> Vec<(Range<usize>, Range<usize>, String)> {
    crumbs
        .iter()
        .map(|c| (c.range.clone(), c.head.clone(), c.name.clone()))
        .collect()
}

#[test]
fn symbols_move_through_generated_edits_as_one_by_one() {
    for seed in 0..60 {
        let mut dice = Dice::new(seed);
        let mut document = document(&mut dice, 150);
        let crumbs: Vec<Crumb> = any(&mut dice, document.text().len_utf16(), 300)
            .into_iter()
            .enumerate()
            .map(|(index, range)| crumb(range, format!("s{index}")))
            .collect();
        let mut reference = crumbs.clone();
        let mut state = ViewState {
            crumbs: crumbs.into(),
            ..ViewState::default()
        };
        for step in 0..80 {
            let change = edit(&mut document, &mut dice);
            shift(&mut state, &change);
            reference_shift(&mut reference, &change);
            assert_eq!(
                places(&state),
                reference_places(&reference),
                "seed {seed}, step {step}, {change:?}"
            );
        }
    }
}

#[test]
fn typing_at_the_start_of_a_long_file_moves_blocks_not_every_symbol() {
    let count = 20_000;
    let mut document = Document::untitled(&"fn a() {}\n".repeat(count));
    let crumbs: Vec<Crumb> = (0..count).map(|i| crumb(i * 10..i * 10 + 9, format!("a{i}"))).collect();
    let mut reference = crumbs.clone();
    let mut state = ViewState {
        crumbs: crumbs.into(),
        ..ViewState::default()
    };
    for _ in 0..3 {
        let change = document
            .apply(Edit {
                range_utf16: 0..0,
                text: "//\n".into(),
            })
            .unwrap();
        shift(&mut state, &change);
        reference_shift(&mut reference, &change);
    }
    assert_eq!(places(&state), reference_places(&reference));
    assert!(
        state.crumbs.touched() <= 3 * BLOCK,
        "{} symbols moved one by one",
        state.crumbs.touched()
    );
}
