//! The colours a server gave the text, and what of them is stale on screen.

use std::ops::Range;

use ide_ui_common::paint::Code;

use super::blocks::Ranged;

/// A stretch the server gave a colour of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painted {
    /// The stretch, in UTF-16 offsets of the document.
    pub range: Range<usize>,
    /// What it is, which decides its colour.
    pub token: Code,
}

impl Ranged for Painted {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn each_range(&mut self, mut f: impl FnMut(&mut Range<usize>)) {
        f(&mut self.range);
    }
}

/// What of the colours on screen edits and scrolling left stale since they were last painted.
#[derive(Debug, Default)]
pub(crate) struct Repaint {
    /// The text the edits touched, with the tokens they took from it. TextKit 2 moves the rendering attributes around
    /// it with the text, so the rest stays right.
    pub(crate) edited: Option<Range<usize>>,
    /// Other lines came on screen.
    pub(crate) screen: bool,
}

/// The tokens of `tokens`, ordered by place and apart from each other, that reach into `range`.
pub(crate) fn overlapping<'a>(tokens: &'a [Painted], range: &Range<usize>) -> &'a [Painted] {
    let mut first = tokens.partition_point(|p| p.range.start < range.start);
    while first > 0 && tokens[first - 1].range.end > range.start {
        first -= 1;
    }
    let last = tokens.partition_point(|p| p.range.start < range.end).max(first);
    &tokens[first..last]
}
