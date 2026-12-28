//! A formatter's text for a document, compared with a snapshot of the document on another thread and made on the
//! document itself only while it still holds the snapshot's text (E323, E330).

use std::fmt;
use std::ops::Range;

use super::{Document, Revision};
use crate::edit::{ByteEdit, Change, EditError, fine_edits_between};
use crate::text::{PositionError, Text};

/// The edits that make a formatter's text of one revision of a document, as `Document::reformat` would make them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reformat {
    revision: Revision,
    edits: Vec<ByteEdit>,
}

impl Reformat {
    /// The edits that turn `text`, the document's text at `revision` as a `Snapshot` holds it, into `formatted`.
    /// The comparison reads `text` in place, so neither text is copied whole, and it may run on any thread.
    ///
    /// ```
    /// use ide_document::{Document, Reformat};
    ///
    /// let mut document = Document::untitled("a=1\n");
    /// let snapshot = document.snapshot();
    /// let plan = Reformat::plan(snapshot.text(), snapshot.revision(), "a = 1\n");
    /// document.apply_reformat(plan).unwrap();
    /// assert_eq!(document.text().to_string(), "a = 1\n");
    /// ```
    pub fn plan(text: &Text, revision: Revision, formatted: &str) -> Reformat {
        Reformat {
            revision,
            edits: fine_edits_between(text, formatted),
        }
    }

    /// The revision whose text the edits change.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// The edits as UTF-16 ranges of `text`, the text they were planned on, each with what takes its place.
    pub fn utf16_edits(&self, text: &Text) -> Result<Vec<(Range<usize>, String)>, PositionError> {
        let edits = self.edits.iter().map(|edit| {
            let range = text.byte_to_utf16(edit.range.start)?..text.byte_to_utf16(edit.range.end)?;
            Ok((range, edit.text.clone()))
        });
        edits.collect()
    }

    /// Whether the formatter left the text as it was.
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReformatError {
    /// The document's text changed since the snapshot the edits were computed from, so they name places of a text
    /// that is gone; the document stays as it is.
    Changed,
    Refused(EditError),
}

impl fmt::Display for ReformatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReformatError::Changed => formatter.write_str("the text changed since it was formatted"),
            ReformatError::Refused(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ReformatError {}

impl Document {
    /// Makes `plan` of this document's text, as `reformat` would have made the formatter's text at the plan's
    /// revision; `Changed`, and nothing changes, once the document is at another revision.
    pub fn apply_reformat(&mut self, plan: Reformat) -> Result<Vec<Change>, ReformatError> {
        if let Some(why) = self.read_only {
            return Err(ReformatError::Refused(EditError::ReadOnly(why)));
        }
        if plan.revision != self.revision {
            return Err(ReformatError::Changed);
        }
        self.make_edits(plan.edits)
            .map_err(|error| ReformatError::Refused(error.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_makes_what_reformat_makes_and_only_on_the_revision_it_was_made_for() {
        let old = "body{color:red}\n.c{padding:3px}\n";
        let new = "body {\n  color: red;\n}\n\n.c {\n  padding: 3px;\n}\n";
        let mut reference = Document::untitled(old);
        let expected = reference.reformat(new).unwrap();

        let mut document = Document::untitled(old);
        let snapshot = document.snapshot();
        let plan = Reformat::plan(&snapshot.text, snapshot.revision, new);
        drop(snapshot);
        assert!(!plan.is_empty());
        assert_eq!(document.apply_reformat(plan.clone()).unwrap(), expected);
        assert_eq!(document.text().to_string(), new);
        assert_eq!(document.apply_reformat(plan), Err(ReformatError::Changed), "made once");
        assert_eq!(document.text().to_string(), new);
    }

    #[test]
    fn typing_after_the_snapshot_keeps_the_typed_text_and_the_plan_is_refused() {
        let mut document = Document::untitled("a=1\n");
        let snapshot = document.snapshot();
        document
            .apply(crate::Edit {
                range_utf16: 3..3,
                text: "2".into(),
            })
            .unwrap();
        let plan = Reformat::plan(&snapshot.text, snapshot.revision, "a = 1\n");
        let revision = document.revision();
        assert_eq!(document.apply_reformat(plan), Err(ReformatError::Changed));
        assert_eq!(document.text().to_string(), "a=12\n");
        assert_eq!(document.revision(), revision);
    }

    #[test]
    fn a_plans_edits_count_in_utf16_and_make_the_formatted_text() {
        let old = Text::new("// 😀\nlet a=1; // 😀\nlet b = 2;\n");
        let new = "// 😀\nlet a = 1; // 😀\nlet b = 2;\n";
        let plan = Reformat::plan(&old, Document::untitled("").revision(), new);
        let mut units: Vec<u16> = old.to_string().encode_utf16().collect();
        for (range, text) in crate::back_to_front(plan.utf16_edits(&old).unwrap()) {
            units.splice(range, text.encode_utf16());
        }
        assert_eq!(String::from_utf16(&units).unwrap(), new);
        assert!(
            plan.utf16_edits(&Text::new("x")).is_err(),
            "a text it was not planned on"
        );
    }

    #[test]
    fn a_formatter_that_changed_nothing_plans_no_edit() {
        let mut document = Document::untitled("same\n");
        let plan = Reformat::plan(document.text(), document.revision(), "same\n");
        assert!(plan.is_empty());
        let revision = document.revision();
        assert_eq!(document.apply_reformat(plan).unwrap(), []);
        assert_eq!(document.revision(), revision);
    }
}
