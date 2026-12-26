//! The document model every consumer without a window reads: the text of one file shared by all views that show it,
//! edits in AppKit's UTF-16 units with what a language server needs to follow them, positions in every unit, the file
//! it comes from and goes back to, changes made to that file by other programs, copies against a crash, colours,
//! bracket pairs and folds by lines, its indentation and the whitespace a save tidies, the edits typing help makes
//! (`typing`), commands on whole lines (`lines`), the ranges of several carets (`carets`) and when it is saved on its own
//! (`auto_save`).
//!
//! AppKit keeps the text it shows and its undo; this model follows every edit the view reports through
//! `Document::apply`, and edits that start here, like a reload or an agent's new text, come back as `Change`s for the
//! view to make.

#![forbid(unsafe_code)]

mod anchor;
pub mod auto_save;
pub mod carets;
mod charset;
mod disk;
mod document;
mod edit;
mod explain;
pub mod git_conflict;
pub mod history;
pub mod line_diff;
pub mod lines;
pub mod merge;
pub mod recovery;
mod revision;
pub mod spacing;
pub mod store;
pub mod syntax;
mod text;
pub mod typing;

pub use anchor::{Anchor, Bias, DocumentId, Resolved};
pub use charset::{Charset, Unmappable};
pub use disk::{FileContent, LARGE_FILE_BYTES, LONG_LINE_CHARS, ReadOnly};
pub use document::{
    ChangedOnDisk, DiskCheck, DiskFound, DiskLook, DiskProbe, Document, LineEnding, LineEndings, MergeError, MergeJob,
    Outcome, Reformat, ReformatError, SaveError, SaveJob, Saved, Settled, Snapshot, replace_bytes,
};
pub use edit::{Change, Edit, EditError, back_to_front};
pub use revision::Revision;
pub use splat_file_state::{Encoding, FileFormat, Fingerprint};
pub use store::{Checksum, New, Store, StoreError};
pub use text::{Point, PositionError, Text, Unit};
