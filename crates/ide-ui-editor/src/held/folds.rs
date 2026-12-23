//! What an editor knows about the ranges that fold and which of them are folded.

use std::ops::Range;
use std::rc::Rc;

use objc2_app_kit::{NSTextContentManager, NSTextElement, NSTextElementProvider};

use super::indents::Indents;

/// Blocks of lines as their first line and their last line, ordered by first line.
pub(crate) type Lines = Rc<[(usize, usize)]>;

/// What a view knows about folds.
#[derive(Debug, Default)]
pub(crate) struct Folds {
    /// The ranges the language server offers, as the first line and the last hidden line.
    pub(crate) server: Option<Lines>,
    /// The indentation's ranges for a revision of the document.
    pub(crate) indented: Option<(ide_document::Revision, Lines)>,
    /// The folded ranges: UTF-16 code units from the start of the second line to the start of the line after the last
    /// hidden one, or the end of the text; sorted by start.
    pub(crate) hidden: Vec<Range<usize>>,
    /// Each line's indentation as far as it was looked at.
    pub(crate) indents: Indents,
}

impl Folds {
    /// Whether TextKit should lay out `element`: not when a fold hides it.
    pub(crate) fn show(&self, manager: &NSTextContentManager, element: &NSTextElement) -> bool {
        if self.hidden.is_empty() {
            return true;
        }
        let Some(range) = element.elementRange() else {
            return true;
        };
        let offset = manager.offsetFromLocation_toLocation(&manager.documentRange().location(), &range.location());
        let Ok(offset) = usize::try_from(offset) else {
            return true;
        };
        !self.hidden.iter().any(|r| r.contains(&offset))
    }
}
