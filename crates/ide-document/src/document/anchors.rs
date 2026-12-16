//! Anchors in a document (E366).

use std::ops::Range;

use super::Document;
use crate::anchor::{Anchor, Bias, DocumentId, Resolved};

impl Document {
    /// Tells this document from every other one, its clones included.
    pub fn id(&self) -> DocumentId {
        self.identity.id()
    }

    /// An anchor at the UTF-16 offset `offset` of the text as it is now, clamped to its end.
    pub fn anchor(&self, offset: usize, bias: Bias) -> Anchor {
        Anchor {
            document: self.id(),
            revision: self.revision,
            offset: offset.min(self.text.len_utf16()),
            bias,
        }
    }

    /// Where `anchor` stands in the text now.
    pub fn resolve(&self, anchor: &Anchor) -> Resolved<usize> {
        if anchor.document != self.id() {
            return Resolved::Expired;
        }
        self.log.resolve(anchor, self.revision)
    }

    /// Where the range from `start` to `end`, two anchors of one revision, stands now, moved and touched as
    /// `Change::carry` moves a range; their biases play no part.
    pub fn resolve_range(&self, start: &Anchor, end: &Anchor) -> Resolved<Range<usize>> {
        let ours = start.document == self.id() && end.document == self.id();
        if !ours || start.revision != end.revision || start.offset > end.offset {
            return Resolved::Expired;
        }
        self.log
            .resolve_range(start.offset..end.offset, start.revision, self.revision)
    }
}
