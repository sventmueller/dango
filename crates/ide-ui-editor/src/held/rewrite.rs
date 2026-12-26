//! What an editor holds while a model rewrites its selection (E571): how far the rewriting is, the place it is about,
//! and the panel that shows it.

pub(crate) mod diff;
pub(crate) mod flow;
pub(crate) mod panel;
pub(crate) mod place;

use std::ops::Range;

use ide_document::{Anchor, Bias, Document, Resolved};
use objc2::rc::Retained;

use self::flow::Flow;
use self::panel::Panel;
use self::place::Side;
use crate::util::Observation;

/// The rewriting an editor shows, and the number of its last request.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) session: Option<Session>,
    pub(crate) runs: u64,
}

/// One rewriting, from the command until the user takes or drops its proposal.
pub(crate) struct Session {
    pub(crate) flow: Flow,
    pub(crate) passage: Passage,
    pub(crate) panel: Retained<Panel>,
    pub(crate) side: Side,
    /// The top and the bottom of the passage in the text as last laid out, infinite beyond what was on screen.
    pub(crate) extent: Range<f64>,
    /// Whether an edit ended its proposal and the panel has yet to say so.
    pub(crate) stale: bool,
    /// Follows the size of the text on screen.
    pub(crate) _watch: Observation,
}

/// The passage a rewriting is about, which follows the edits elsewhere (E366).
#[derive(Debug, Clone)]
pub(crate) struct Passage {
    /// `None` once its text is gone.
    anchors: Option<(Anchor, Anchor)>,
    empty: bool,
}

/// What edits of the document did to a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moved {
    /// Nothing but its place.
    Untouched,
    /// Its text is another one now.
    Changed,
    /// Its text is gone.
    Gone,
}

impl Passage {
    /// The UTF-16 `range` of `document`.
    pub(crate) fn new(document: &Document, range: &Range<usize>) -> Passage {
        Passage {
            anchors: Some(anchors(document, range)),
            empty: range.is_empty(),
        }
    }

    /// Where it is in `document`, in UTF-16 offsets.
    pub(crate) fn range(&self, document: &Document) -> Option<Range<usize>> {
        let (start, end) = self.anchors.as_ref()?;
        document.resolve_range(start, end).position()
    }

    /// Follows the edits `document` took since the last call.
    pub(crate) fn follow(&mut self, document: &Document) -> Moved {
        let Some((start, end)) = &self.anchors else {
            return Moved::Gone;
        };
        let (to, touched) = match document.resolve_range(start, end) {
            Resolved::At { to, touched } if self.empty || !to.is_empty() => (to, touched),
            _ => {
                self.anchors = None;
                return Moved::Gone;
            }
        };
        // Text typed exactly at an empty range is an edit elsewhere for `resolve_range`, but new text belongs behind it.
        let behind = document.resolve(start).position();
        let typed = self.empty && behind != document.resolve(end).position();
        let to = behind.filter(|_| typed).map_or(to, |at| at..at);
        // Anew at every edit, so that the document's bounded history never runs out under an open panel.
        self.anchors = Some(anchors(document, &to));
        if touched || typed {
            Moved::Changed
        } else {
            Moved::Untouched
        }
    }
}

fn anchors(document: &Document, range: &Range<usize>) -> (Anchor, Anchor) {
    (
        document.anchor(range.start, Bias::Right),
        document.anchor(range.end, Bias::Left),
    )
}

#[cfg(test)]
mod tests {
    use ide_document::Edit;

    use super::*;

    fn edited(passage: &mut Passage, document: &mut Document, range: Range<usize>, text: &str) -> Moved {
        let edit = Edit {
            range_utf16: range,
            text: text.into(),
        };
        document.apply(edit).unwrap();
        passage.follow(document)
    }

    #[test]
    fn a_passage_follows_edits_elsewhere_and_notices_those_inside() {
        let mut document = Document::untitled("one two three");
        let mut two = Passage::new(&document, &(4..7));
        assert_eq!(edited(&mut two, &mut document, 0..3, "1"), Moved::Untouched);
        assert_eq!(two.range(&document), Some(2..5));
        assert_eq!(edited(&mut two, &mut document, 5..5, "!"), Moved::Untouched);
        assert_eq!(edited(&mut two, &mut document, 2..2, "?"), Moved::Untouched);
        assert_eq!(two.range(&document), Some(3..6));
        assert_eq!(edited(&mut two, &mut document, 4..5, "WW"), Moved::Changed);
        assert_eq!(two.range(&document), Some(3..7));
        assert_eq!(edited(&mut two, &mut document, 0..1, ""), Moved::Untouched);
    }

    #[test]
    fn a_passage_whose_text_goes_is_gone_but_a_place_to_insert_stays() {
        let mut document = Document::untitled("one two three");
        let mut two = Passage::new(&document, &(4..7));
        let mut caret = Passage::new(&document, &(5..5));
        assert_eq!(edited(&mut two, &mut document, 3..8, ""), Moved::Gone);
        assert_eq!((two.follow(&document), two.range(&document)), (Moved::Gone, None));
        assert_eq!(caret.follow(&document), Moved::Changed);
        assert_eq!(caret.range(&document), Some(3..3));
    }

    #[test]
    fn typing_at_a_place_to_insert_changes_it_and_edits_beside_it_do_not() {
        let mut document = Document::untitled("one two three");
        let mut caret = Passage::new(&document, &(5..5));
        assert_eq!(edited(&mut caret, &mut document, 5..5, "abc"), Moved::Changed);
        assert_eq!(
            caret.range(&document),
            Some(8..8),
            "new text goes behind what was typed"
        );
        assert_eq!(edited(&mut caret, &mut document, 8..9, "W"), Moved::Untouched);
        assert_eq!(edited(&mut caret, &mut document, 5..8, ""), Moved::Untouched);
        assert_eq!(edited(&mut caret, &mut document, 0..0, "x"), Moved::Untouched);
        assert_eq!(caret.range(&document), Some(6..6));
    }

    #[test]
    fn a_passage_outlives_the_documents_history_of_edits() {
        let mut document = Document::untitled("one two three");
        let mut two = Passage::new(&document, &(4..7));
        for _ in 0..5000 {
            assert_eq!(edited(&mut two, &mut document, 0..0, "x"), Moved::Untouched);
        }
        assert_eq!(two.range(&document), Some(5004..5007));
    }
}
