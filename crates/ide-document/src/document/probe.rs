//! A look at a document's file from another thread, with what its change means for the document compared there too, and
//! what the document takes of it.

use std::io;
use std::path::PathBuf;

use splat_file_state::{Fingerprint, Stamp};

use super::merging::Basis;
use super::{Document, MergeError, Outcome, Settled};
use crate::disk::{self, FileContent};

/// What the document knows of its file, to look at the file from another thread.
#[derive(Debug, Clone, PartialEq)]
pub struct DiskProbe {
    pub(super) path: PathBuf,
    pub(super) stamp: Stamp,
    pub(super) fingerprint: Fingerprint,
    /// The encoding the user chose for the file, which a changed file is read in again.
    pub(super) charset: Option<crate::charset::Charset>,
}

impl DiskProbe {
    /// Looks at the file: the date and size decide whether to read it, the content whether it changed.
    pub fn check(&self) -> io::Result<DiskCheck> {
        let now = disk::stamp(&self.path);
        if now == self.stamp {
            return Ok(DiskCheck::Unchanged);
        }
        let content = match FileContent::read_as(&self.path, self.charset) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(DiskCheck::Missing),
            Err(error) => return Err(error),
        };
        if content.fingerprint == self.fingerprint {
            Ok(DiskCheck::Touched(content.stamp))
        } else {
            Ok(DiskCheck::Changed(content))
        }
    }
}

/// What a look at the file found.
#[derive(Debug, Clone)]
pub enum DiskCheck {
    /// The file has the date and size it had.
    Unchanged,
    /// The file holds what it held, under a new date.
    Touched(Stamp),
    /// The file holds something else.
    Changed(FileContent),
    /// There is no file at the path.
    Missing,
}

/// A look at a document's file that also compares a changed file with the document, for another thread.
#[derive(Debug, Clone)]
pub struct DiskLook {
    probe: DiskProbe,
    basis: Basis,
}

/// What a [`DiskLook`] found, for [`Document::take_found`].
#[derive(Debug, Clone)]
pub struct DiskFound {
    /// What the document knew of its file, and its revision, when the look began.
    probe: DiskProbe,
    revision: super::Revision,
    found: Found,
}

#[derive(Debug, Clone)]
enum Found {
    Unchanged,
    Touched(Stamp),
    Missing,
    /// The file changed and the document did not, or both hold the same.
    Settled(Box<Settled>),
    Diverged(Box<FileContent>),
}

impl DiskLook {
    /// Looks at the file and compares what changed there with the document, which may take some hundred milliseconds.
    pub fn run(self) -> io::Result<DiskFound> {
        let found = match self.probe.check()? {
            DiskCheck::Unchanged => Found::Unchanged,
            DiskCheck::Touched(stamp) => Found::Touched(stamp),
            DiskCheck::Missing => Found::Missing,
            DiskCheck::Changed(content) if self.basis.needs_merge(&content) => Found::Diverged(Box::new(content)),
            // Without changes on both sides there is no conflict that would need the labels.
            DiskCheck::Changed(content) => Found::Settled(Box::new(self.basis.clone().with(content).run("", ""))),
        };
        Ok(DiskFound {
            probe: self.probe,
            revision: self.basis.revision,
            found,
        })
    }
}

impl DiskFound {
    /// Whether taking it edits the document's text.
    pub fn edits_text(&self) -> bool {
        matches!(&self.found, Found::Settled(settled) if settled.edits())
    }
}

impl Document {
    /// What to look at the file with, for a document that has one.
    pub fn disk_probe(&self) -> Option<DiskProbe> {
        let path = self.path.clone()?;
        let (stamp, fingerprint) = self
            .disk
            .as_ref()
            .filter(|disk| !disk.removed)
            .map_or((Stamp::UNREACHABLE, Fingerprint::default()), |disk| {
                (disk.stamp, disk.fingerprint)
            });
        Some(DiskProbe {
            path,
            stamp,
            fingerprint,
            charset: self.charset,
        })
    }

    /// The look at the document's file as the document is now, for another thread; `None` without a file.
    pub fn disk_look(&self) -> Option<DiskLook> {
        Some(DiskLook {
            probe: self.disk_probe()?,
            basis: self.basis(),
        })
    }

    /// Follows what a look at the file found. A document without changes of its own takes a changed file as it is; one
    /// with changes keeps them. `MergeError::Changed` where the document or what it knows of its file is not what the
    /// look began with, which then stays as it is until another look.
    pub fn take_found(&mut self, found: DiskFound) -> Result<Outcome, MergeError> {
        if self.disk_probe().as_ref() != Some(&found.probe) {
            return Err(MergeError::Changed);
        }
        Ok(match found.found {
            Found::Unchanged => Outcome::Unchanged,
            Found::Touched(stamp) => {
                if let Some(disk) = &mut self.disk {
                    disk.stamp = stamp;
                }
                Outcome::Unchanged
            }
            Found::Missing => {
                if let Some(disk) = &mut self.disk {
                    disk.removed = true;
                    disk.stamp = Stamp::UNREACHABLE;
                }
                self.refresh_dirty();
                Outcome::Removed
            }
            // Typing on in a document with changes of its own must not put the news off for as long as it lasts.
            Found::Diverged(content) if self.revision == found.revision || self.basis().needs_merge(&content) => {
                Outcome::Diverged(*content)
            }
            Found::Diverged(_) => return Err(MergeError::Changed),
            Found::Settled(settled) => {
                let reloads = settled.reloads;
                let changes = self.settle(*settled)?;
                if reloads {
                    Outcome::Reloaded(changes)
                } else {
                    Outcome::Kept
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{ChangedOnDisk, Edit};
    use ide_core::testing::scratch;

    fn open(dir: &Path, text: &str) -> (Document, PathBuf) {
        let path = dir.join("a.txt");
        std::fs::write(&path, text).unwrap();
        (Document::open(&path).unwrap(), path)
    }

    fn type_at_start(document: &mut Document, text: &str) {
        let edit = Edit {
            range_utf16: 0..0,
            text: text.into(),
        };
        document.apply(edit).unwrap();
    }

    fn look(document: &Document) -> DiskFound {
        document.disk_look().unwrap().run().unwrap()
    }

    #[test]
    fn a_reload_compared_before_typing_loses_none_of_it() {
        let dir = scratch("look-typing");
        let (mut document, path) = open(&dir, "one\ntwo\n");
        std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
        let found = look(&document);
        assert!(found.edits_text());
        type_at_start(&mut document, "mine ");
        assert_eq!(document.take_found(found).unwrap_err(), MergeError::Changed);
        assert_eq!(document.text().to_string(), "mine one\ntwo\n");
        let again = look(&document);
        assert!(!again.edits_text());
        let Outcome::Diverged(content) = document.take_found(again).unwrap() else {
            panic!("both changed");
        };
        assert_eq!(content.text, "one\ntwo\nthree\n");
        assert_eq!(document.text().to_string(), "mine one\ntwo\n");
    }

    #[test]
    fn a_change_on_both_sides_is_told_while_typing_goes_on_unless_the_typing_was_taken_back() {
        let dir = scratch("look-diverged");
        let (mut document, path) = open(&dir, "one\n");
        type_at_start(&mut document, "a");
        std::fs::write(&path, "other\n").unwrap();
        let found = look(&document);
        type_at_start(&mut document, "b");
        assert!(matches!(document.take_found(found.clone()), Ok(Outcome::Diverged(_))));
        document
            .apply(Edit {
                range_utf16: 0..2,
                text: String::new(),
            })
            .unwrap();
        assert_eq!(document.take_found(found).unwrap_err(), MergeError::Changed);
        let found = look(&document);
        assert!(matches!(document.take_found(found), Ok(Outcome::Reloaded(_))));
        assert_eq!(document.text().to_string(), "other\n");
    }

    #[test]
    fn a_look_from_before_a_save_or_another_look_is_not_followed() {
        let dir = scratch("look-save");
        let (mut document, path) = open(&dir, "one\n");
        std::fs::write(&path, "first\n").unwrap();
        let first = look(&document);
        std::fs::write(&path, "second one\n").unwrap();
        let second = look(&document);
        document.take_found(second).unwrap();
        assert_eq!(document.take_found(first).unwrap_err(), MergeError::Changed);
        assert_eq!(document.text().to_string(), "second one\n");

        type_at_start(&mut document, "my ");
        std::fs::write(&path, "third\n").unwrap();
        let before = look(&document);
        let job = document.begin_save(ChangedOnDisk::Overwrite, None).unwrap();
        document.end_save(job.run().unwrap());
        assert_eq!(document.take_found(before).unwrap_err(), MergeError::Changed);
        assert!(!document.is_dirty());
        let after = look(&document);
        assert!(matches!(document.take_found(after), Ok(Outcome::Unchanged)));
    }

    #[test]
    fn a_reload_takes_the_line_breaks_and_the_base_worked_out_with_it() {
        let dir = scratch("look-breaks");
        let (mut document, path) = open(&dir, "one\ntwo\n");
        std::fs::write(&path, "one\r\ntwo\r\n").unwrap();
        let found = look(&document);
        assert!(matches!(document.take_found(found), Ok(Outcome::Reloaded(_))));
        assert_eq!(document.line_endings(), super::super::LineEndings::of(document.text()));
        assert!(!document.is_dirty());
        assert_eq!(document.written_bytes().unwrap(), b"one\r\ntwo\r\n");
    }
}
