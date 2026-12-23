//! The merge of a file's new version into a document with changes of its own, compared on another thread and made on
//! the document only while it still holds the text and the file's version the comparison started from.

use std::fmt;

use super::{Document, LineEndings, Revision};
use crate::disk::{FileContent, ReadOnly};
use crate::edit::{ByteEdit, Change, EditError, edits_between};
use crate::merge::{self, Reconciliation};
use crate::text::Text;

/// What a comparison with a new version of the file needs of a document, taken without a copy of its texts.
#[derive(Debug, Clone)]
pub(super) struct Basis {
    pub(super) revision: Revision,
    /// The file's text the document started from, with the number of that version.
    base: Option<(Text, u64)>,
    buffer: Text,
    /// The document shows its file with replacement characters.
    lossy: bool,
    dirty: bool,
}

impl Basis {
    /// Whether taking the file's new version `disk` needs a merge, as both it and the document changed; told by
    /// comparing whole texts, never by lines.
    pub(super) fn needs_merge(&self, disk: &FileContent) -> bool {
        if self.lossy {
            return false;
        }
        if disk.read_only.is_some_and(ReadOnly::is_lossy) {
            return self.dirty;
        }
        let new = disk.text.as_str();
        self.base
            .as_ref()
            .is_some_and(|(base, _)| *self.buffer.rope() != *new && *base.rope() != *new && *base != self.buffer)
    }

    pub(super) fn with(self, disk: FileContent) -> MergeJob {
        MergeJob { basis: self, disk }
    }
}

/// The merge of a file's new version into a document, for another thread.
#[derive(Debug, Clone)]
pub struct MergeJob {
    basis: Basis,
    disk: FileContent,
}

/// What a document does to take a version of its file with a text to go with it, worked out ahead.
#[derive(Debug, Clone)]
pub(super) struct Adoption {
    pub(super) edits: Vec<ByteEdit>,
    /// The file's text where the document's differs from it.
    pub(super) base: Option<Text>,
    pub(super) line_endings: LineEndings,
}

impl Adoption {
    /// What makes a document that holds `buffer` one that holds `text` over the file's version `disk`.
    pub(super) fn of(buffer: &Text, disk: &FileContent, text: &str) -> Adoption {
        Adoption {
            edits: edits_between(buffer, text),
            base: (text != disk.text).then(|| Text::new(&disk.text)),
            line_endings: LineEndings::of_chunks(std::iter::once(text)),
        }
    }
}

/// The text a merge settled on, as edits of the document it was compared with.
#[derive(Debug, Clone)]
pub struct Settled {
    revision: Revision,
    generation: Option<u64>,
    disk: FileContent,
    adoption: Adoption,
    /// The text is the file's, which the document had no changes of its own to keep from.
    pub(super) reloads: bool,
    conflicts: usize,
}

/// Why a settled merge was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeError {
    /// The document's text or its file's version changed since the merge was compared; the document stays as it is.
    Changed,
    /// The document refused the edits.
    Refused(EditError),
}

impl fmt::Display for MergeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MergeError::Changed => formatter.write_str("the text changed since it was merged"),
            MergeError::Refused(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for MergeError {}

impl MergeJob {
    /// How the texts reconcile, with the document's text and the file's version.
    pub(super) fn reconciled(self) -> (Reconciliation, String, FileContent) {
        let Basis {
            base,
            buffer,
            lossy: shown_lossy,
            dirty,
            ..
        } = self.basis;
        let buffer = buffer.to_string();
        let base = base.map(|(base, _)| base.to_string());
        let content = &self.disk;
        let lossy = content.read_only.is_some_and(ReadOnly::is_lossy);
        let reconciliation = if shown_lossy || lossy && !dirty {
            Reconciliation::Reload
        } else if lossy {
            let base = base.as_deref().unwrap_or(&buffer);
            Reconciliation::Conflict(merge::whole_text_conflict(base, &buffer, &content.text))
        } else {
            merge::reconcile(base.as_deref().unwrap_or(&content.text), &buffer, &content.text)
        };
        (reconciliation, buffer, self.disk)
    }

    /// Compares the texts, which may take some hundred milliseconds, and settles on one with the changes of both;
    /// places both changed stand between conflict markers under `buffer_label` and `disk_label`.
    ///
    /// ```
    /// use ide_document::{DiskCheck, Document, Edit};
    ///
    /// let path = std::env::temp_dir().join(format!("merge-example-{}.txt", std::process::id()));
    /// std::fs::write(&path, "one\ntwo\nthree\n")?;
    /// let mut document = Document::open(&path)?;
    /// document.apply(Edit { range_utf16: 0..3, text: "ONE".into() }).unwrap();
    /// std::fs::write(&path, "one\ntwo\nthree\nfour\n")?;
    /// let Some(Ok(DiskCheck::Changed(disk))) = document.disk_probe().map(|probe| probe.check()) else { panic!() };
    /// let settled = document.merge_job(disk).run("mine", "the file's");
    /// document.settle(settled).unwrap();
    /// assert_eq!(document.text().to_string(), "ONE\ntwo\nthree\nfour\n");
    /// # std::fs::remove_file(&path)?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn run(self, buffer_label: &str, disk_label: &str) -> Settled {
        ide_core::main_guard::blocking("merging a file's change");
        let (revision, buffer) = (self.basis.revision, self.basis.buffer.clone());
        let generation = self.basis.base.as_ref().map(|(_, generation)| *generation);
        let (reconciliation, own, disk) = self.reconciled();
        let reloads = matches!(reconciliation, Reconciliation::Reload);
        let (text, conflicts) = match reconciliation {
            Reconciliation::Reload => (None, 0),
            Reconciliation::KeepBuffer => (Some(own), 0),
            Reconciliation::Merged(text) => (Some(text), 0),
            Reconciliation::Conflict(conflict) => (
                Some(conflict.with_markers(buffer_label, disk_label)),
                conflict.hunks().len(),
            ),
        };
        let text = text.as_deref().unwrap_or(&disk.text);
        Settled {
            revision,
            generation,
            adoption: Adoption::of(&buffer, &disk, text),
            reloads,
            conflicts,
            disk,
        }
    }
}

impl Settled {
    /// How many places both sides changed, each between conflict markers in the text.
    pub fn conflicts(&self) -> usize {
        self.conflicts
    }

    /// Whether the merge makes edits of the document.
    pub(super) fn edits(&self) -> bool {
        !self.adoption.edits.is_empty()
    }

    /// Whether the merge took in `disk`, rather than an earlier or later version of the file.
    pub fn merges(&self, disk: &FileContent) -> bool {
        self.disk.stamp == disk.stamp && self.disk.checksum == disk.checksum
    }
}

impl Document {
    pub(super) fn basis(&self) -> Basis {
        Basis {
            revision: self.revision,
            base: self.disk.as_ref().map(|disk| (disk.base.clone(), disk.generation)),
            buffer: self.text.clone(),
            lossy: self.read_only.is_some_and(ReadOnly::is_lossy),
            dirty: self.dirty,
        }
    }

    /// The merge of the file's new version `disk` into the document as it is now, for another thread.
    pub fn merge_job(&self, disk: FileContent) -> MergeJob {
        self.basis().with(disk)
    }

    /// Takes the file's version `settled` merged and the text it settled on, like `adopt_disk`; nothing once the
    /// document or its file's version is not the one it was compared with.
    pub fn settle(&mut self, settled: Settled) -> Result<Vec<Change>, MergeError> {
        let generation = self.disk.as_ref().map(|disk| disk.generation);
        if (self.revision, generation) != (settled.revision, settled.generation) {
            return Err(MergeError::Changed);
        }
        self.make_adoption(settled.disk, settled.adoption)
            .map_err(MergeError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DiskCheck, Edit};
    use ide_core::testing::scratch;
    use std::path::{Path, PathBuf};

    const BASE: &str = "one\ntwo\nthree\nfour\n";

    fn file(dir: &Path) -> PathBuf {
        let path = dir.join("list.txt");
        std::fs::write(&path, BASE).unwrap();
        path
    }

    fn type_at_start(document: &mut Document, text: &str) {
        document
            .apply(Edit {
                range_utf16: 0..0,
                text: text.into(),
            })
            .unwrap();
    }

    /// The version of the file of `document` once it holds `text`.
    fn changed(document: &Document, text: &str) -> FileContent {
        let probe = document.disk_probe().unwrap();
        std::fs::write(document.path().unwrap(), text).unwrap();
        match probe.check().unwrap() {
            DiskCheck::Changed(content) => content,
            other => panic!("the file changed, not {other:?}"),
        }
    }

    #[test]
    fn a_merge_needs_changes_on_both_sides() {
        let dir = scratch("merge-needs");
        let mut document = Document::open(file(&dir)).unwrap();
        let theirs = changed(&document, "one\ntwo\nthree\nFOUR\n");
        assert!(
            !document.basis().needs_merge(&theirs),
            "the document has no changes of its own"
        );
        type_at_start(&mut document, ">");
        assert!(document.basis().needs_merge(&theirs));
        let mine = changed(&document, &document.text().to_string());
        assert!(
            !document.basis().needs_merge(&mine),
            "the file holds the document's text"
        );
        let base = FileContent {
            text: BASE.into(),
            ..theirs
        };
        assert!(
            !document.basis().needs_merge(&base),
            "the file holds what the document started from"
        );
        assert!(!Document::untitled("text").basis().needs_merge(&base));
    }

    #[test]
    fn a_settled_merge_holds_both_changes_and_leaves_the_document_unsaved() {
        let dir = scratch("merge-both");
        let mut document = Document::open(file(&dir)).unwrap();
        type_at_start(&mut document, ">");
        let disk = changed(&document, "one\ntwo\nthree\nFOUR\n");
        let settled = document.merge_job(disk.clone()).run("mine", "theirs");
        assert!(settled.merges(&disk));
        assert_eq!(settled.conflicts(), 0);
        let changes = document.settle(settled).unwrap();
        assert_eq!(document.text().to_string(), ">one\ntwo\nthree\nFOUR\n");
        assert_eq!(changes.len(), 1, "only the file's change is an edit: {changes:?}");
        assert!(document.is_dirty());
        let again = document.disk_probe().unwrap().check().unwrap();
        assert!(matches!(again, DiskCheck::Unchanged), "the version counts as known");
    }

    #[test]
    fn places_both_changed_stand_between_markers() {
        let dir = scratch("merge-conflict");
        let mut document = Document::open(file(&dir)).unwrap();
        type_at_start(&mut document, ">");
        let disk = changed(&document, "ONE\ntwo\nthree\nfour\n");
        let settled = document.merge_job(disk).run("mine", "theirs");
        assert_eq!(settled.conflicts(), 1);
        document.settle(settled).unwrap();
        let text = document.text().to_string();
        assert!(
            text.starts_with("<<<<<<< mine\n>one\n=======\nONE\n>>>>>>> theirs\ntwo\n"),
            "{text}"
        );
    }

    #[test]
    fn a_merge_compared_before_an_edit_or_a_save_is_not_made() {
        let dir = scratch("merge-stale");
        let mut document = Document::open(file(&dir)).unwrap();
        type_at_start(&mut document, ">");
        let disk = changed(&document, "one\ntwo\nthree\nFOUR\n");
        let before_edit = document.merge_job(disk.clone()).run("mine", "theirs");
        type_at_start(&mut document, ">");
        assert_eq!(document.settle(before_edit).unwrap_err(), MergeError::Changed);
        assert_eq!(document.text().to_string(), ">>one\ntwo\nthree\nfour\n");

        let before_adopting = document.merge_job(disk.clone()).run("mine", "theirs");
        let own = document.text().to_string();
        document.adopt_disk(disk.clone(), &own).unwrap();
        assert_eq!(document.settle(before_adopting).unwrap_err(), MergeError::Changed);

        let later = changed(&document, "one\n");
        assert!(!document.merge_job(disk).run("mine", "theirs").merges(&later));
    }
}
