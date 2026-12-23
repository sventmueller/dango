//! Generated ranges and edits for the tests that hold the blockwise shifting against the per-item one (E333), from a
//! fixed seed so that a failing sequence comes again.

use std::ops::Range;

use ide_document::{Change, Document, Edit};

use super::Blocks;
use crate::held::tokens::Painted;
use splat_markdown::highlight::Token;

/// A xorshift generator.
pub(crate) struct Dice(u64);

impl Dice {
    pub(crate) fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// A number below `n`, which must not be 0.
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).expect("below a usize")
    }
}

/// A document of `lines` lines of ASCII text of different lengths.
pub(crate) fn document(dice: &mut Dice, lines: usize) -> Document {
    let text: String = (0..lines)
        .map(|_| format!("{}\n", "abcdefghij".repeat(dice.below(8))))
        .collect();
    Document::untitled(&text)
}

/// Ranges within `length`, ordered by place and apart from each other, some of them empty, as tokens are.
pub(crate) fn apart(dice: &mut Dice, length: usize) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut at = dice.below(3);
    while at < length {
        let end = (at + [0, 1, 2, 3, 5, 9][dice.below(6)]).min(length);
        ranges.push(at..end);
        at = end + dice.below(4);
    }
    ranges
}

/// `count` ranges within `length` in any order, overlapping or nested, some of them empty.
pub(crate) fn any(dice: &mut Dice, length: usize, count: usize) -> Vec<Range<usize>> {
    (0..count)
        .map(|_| {
            let start = dice.below(length + 1);
            let end = (start + [0, 1, 4, 20, 200][dice.below(5)]).min(length);
            start..end
        })
        .collect()
}

/// An edit of `document` as typing, pasting and deleting make them, a quarter of them at its very start.
pub(crate) fn edit(document: &mut Document, dice: &mut Dice) -> Change {
    let length = document.text().len_utf16();
    let start = if dice.below(4) == 0 { 0 } else { dice.below(length + 1) };
    let end = (start + [0, 0, 1, 3, 40][dice.below(5)]).min(length);
    let text = ["", "x", "ab", "\n", "é\n", "abc\ndef"][dice.below(6)];
    document
        .apply(Edit {
            range_utf16: start..end,
            text: text.into(),
        })
        .expect("an edit within the text")
}

pub(crate) fn painted(range: Range<usize>) -> Painted {
    Painted {
        range,
        token: Token::Url,
    }
}

#[test]
fn the_items_near_a_stretch_hold_every_token_that_reaches_into_it_after_edits() {
    for seed in 0..40 {
        let mut dice = Dice::new(seed);
        let mut document = document(&mut dice, 120);
        let mut flat: Vec<Painted> = apart(&mut dice, document.text().len_utf16())
            .into_iter()
            .map(painted)
            .collect();
        let mut blocks = Blocks::from(flat.clone());
        for _ in 0..60 {
            let change = edit(&mut document, &mut dice);
            flat.retain_mut(|p| change.carry(&mut p.range));
            blocks.shift(&change, |p| change.carry(&mut p.range));
            let length = document.text().len_utf16();
            let start = dice.below(length + 1);
            let range = start..(start + dice.below(300)).min(length);
            let near = blocks.near(&range);
            assert_eq!(
                crate::held::tokens::overlapping(&near, &range),
                crate::held::tokens::overlapping(&flat, &range),
                "seed {seed}, {range:?}"
            );
        }
        let resolved: Vec<Painted> = blocks.iter().map(|p| p.resolved()).collect();
        assert_eq!(resolved, flat, "seed {seed}");
        assert_eq!(blocks.into_vec(), flat, "seed {seed}");
    }
}
