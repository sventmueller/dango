//! Positions that follow the edits of their document (E366): an anchor names a UTF-16 offset in one revision of one
//! document, and the document's bounded history of edits carries it to the revision it has now.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::document::Revision;
use crate::edit::{Change, carry};

/// How many edits a document remembers for its anchors; an anchor from before them has expired.
const KEPT: usize = 2048;

/// Tells one document from every other one of the run; a clone of a document is another document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DocumentId(u64);

/// The identity a document holds, which a clone does not share.
#[derive(Debug)]
pub(crate) struct Identity(DocumentId);

impl Identity {
    pub(crate) fn fresh() -> Identity {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Identity(DocumentId(NEXT.fetch_add(1, Ordering::Relaxed)))
    }

    pub(crate) fn id(&self) -> DocumentId {
        self.0
    }
}

impl Clone for Identity {
    fn clone(&self) -> Identity {
        Identity::fresh()
    }
}

/// Which side of text inserted exactly at an anchor it ends up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bias {
    /// In front of the inserted text, as `Change::carry` keeps an empty range.
    Left,
    /// Behind the inserted text.
    Right,
}

/// A UTF-16 offset in the text a document had at `revision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Anchor {
    pub document: DocumentId,
    pub revision: Revision,
    pub offset: usize,
    pub bias: Bias,
}

/// Where an anchor, or a range between two, stands in the document's text now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved<T> {
    /// Its place now; `touched` when an edit since replaced text at it, as `Change::carry` reports.
    At { to: T, touched: bool },
    /// The document's history no longer reaches back to the anchor's revision, or the anchor is of another document.
    Expired,
}

impl<T> Resolved<T> {
    /// Its place now, touched or not.
    pub fn position(self) -> Option<T> {
        match self {
            Resolved::At { to, .. } => Some(to),
            Resolved::Expired => None,
        }
    }

    /// Its place now, unless an edit touched it.
    pub fn untouched(self) -> Option<T> {
        match self {
            Resolved::At { to, touched: false } => Some(to),
            _ => None,
        }
    }
}

/// One edit as anchors follow it: the UTF-16 range it replaced and the length of its text.
#[derive(Debug, Clone)]
struct Step {
    replaced: Range<usize>,
    inserted: usize,
}

/// The last `KEPT` edits of a document, the newest last; the edit at index `i` made revision `first + i`.
#[derive(Debug, Clone, Default)]
pub(crate) struct EditLog {
    first: u64,
    steps: VecDeque<Step>,
}

impl EditLog {
    pub(crate) fn record(&mut self, change: &Change) {
        if self.steps.is_empty() {
            self.first = change.revision.get();
        }
        self.steps.push_back(Step {
            replaced: change.utf16.clone(),
            inserted: change.text_utf16,
        });
        if self.steps.len() > KEPT {
            self.steps.pop_front();
            self.first += 1;
        }
    }

    /// The edits made after `revision`, oldest first, if the log holds every one up to `now`.
    fn since(&self, revision: Revision, now: Revision) -> Option<impl Iterator<Item = &Step>> {
        let (from, now) = (revision.get(), now.get());
        let newest = self.first + self.steps.len() as u64;
        if from > now || (!self.steps.is_empty() && newest != now + 1) {
            return None;
        }
        let skip = if from == now {
            self.steps.len()
        } else {
            usize::try_from((from + 1).checked_sub(self.first)?).ok()?
        };
        (skip <= self.steps.len()).then(|| self.steps.iter().skip(skip))
    }

    pub(crate) fn resolve(&self, anchor: &Anchor, now: Revision) -> Resolved<usize> {
        let Some(steps) = self.since(anchor.revision, now) else {
            return Resolved::Expired;
        };
        let (mut at, mut touched) = (anchor.offset, false);
        for step in steps {
            let old = &step.replaced;
            let inserted_here = old.is_empty() && at == old.start;
            if inserted_here && anchor.bias == Bias::Right {
                at += step.inserted;
                continue;
            }
            let mut point = at..at;
            touched |= !carry(&mut point, old, step.inserted);
            at = match anchor.bias {
                Bias::Left => point.start,
                Bias::Right => point.end,
            };
        }
        Resolved::At { to: at, touched }
    }

    pub(crate) fn resolve_range(
        &self,
        range: Range<usize>,
        revision: Revision,
        now: Revision,
    ) -> Resolved<Range<usize>> {
        let Some(steps) = self.since(revision, now) else {
            return Resolved::Expired;
        };
        let (mut range, mut touched) = (range, false);
        for step in steps {
            touched |= !carry(&mut range, &step.replaced, step.inserted);
        }
        Resolved::At { to: range, touched }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bias, Document, Edit, Resolved};

    fn edit(document: &mut Document, range: std::ops::Range<usize>, text: &str) {
        document
            .apply(Edit {
                range_utf16: range,
                text: text.into(),
            })
            .unwrap();
    }

    #[test]
    fn an_anchor_follows_edits_before_it_and_is_touched_by_edits_around_it() {
        let mut document = Document::untitled("one two three");
        let two = document.anchor(4, Bias::Left);
        edit(&mut document, 0..3, "1");
        assert_eq!(document.resolve(&two), Resolved::At { to: 2, touched: false });
        edit(&mut document, 8..8, "!");
        assert_eq!(document.resolve(&two), Resolved::At { to: 2, touched: false });
        edit(&mut document, 1..3, "");
        assert_eq!(document.resolve(&two), Resolved::At { to: 1, touched: true });
    }

    #[test]
    fn the_bias_says_which_side_of_an_insertion_an_anchor_takes() {
        let mut document = Document::untitled("ab");
        let left = document.anchor(1, Bias::Left);
        let right = document.anchor(1, Bias::Right);
        edit(&mut document, 1..1, "xyz");
        assert_eq!(document.resolve(&left).untouched(), Some(1));
        assert_eq!(document.resolve(&right).untouched(), Some(4));
    }

    #[test]
    fn an_anchor_expires_beyond_the_history_and_in_another_document() {
        let mut document = Document::untitled("a");
        let early = document.anchor(0, Bias::Left);
        let other = Document::untitled("a");
        assert_eq!(other.resolve(&early), Resolved::Expired);
        let clone = document.clone();
        assert_eq!(clone.resolve(&early), Resolved::Expired, "a clone is another document");
        for _ in 0..super::KEPT {
            edit(&mut document, 0..0, "x");
        }
        assert!(
            document.resolve(&early).position().is_some(),
            "the history reaches back just far enough"
        );
        edit(&mut document, 0..0, "x");
        assert_eq!(document.resolve(&early), Resolved::Expired);
        let now = document.anchor(3, Bias::Left);
        assert_eq!(document.resolve(&now).untouched(), Some(3));
    }

    #[test]
    fn a_range_follows_as_change_carry_moves_it() {
        let mut document = Document::untitled("0123456789");
        let (start, end) = (document.anchor(2, Bias::Right), document.anchor(5, Bias::Left));
        edit(&mut document, 0..0, "ab");
        assert_eq!(
            document.resolve_range(&start, &end),
            Resolved::At {
                to: 4..7,
                touched: false
            }
        );
        edit(&mut document, 5..5, "x");
        assert_eq!(
            document.resolve_range(&start, &end),
            Resolved::At {
                to: 4..8,
                touched: true
            }
        );
    }
}
