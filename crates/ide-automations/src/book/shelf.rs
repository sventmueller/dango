//! Where a [`super::Book`] is kept: in a file of its own, or on a shelf whoever opens it brings.

use std::io;
use std::path::PathBuf;

use ide_core::atomic_write;

use super::{Stored, Written};

/// Keeps the content of a book somewhere else than in a plain file, such as sealed.
pub trait Shelf: Send {
    /// None where nothing was kept yet.
    fn read(&self) -> io::Result<Option<Vec<u8>>>;

    /// Returns once the content is on the disk.
    fn write(&self, content: &[u8]) -> io::Result<()>;
}

/// Where a book is kept.
#[derive(Default)]
pub(super) enum Place {
    #[default]
    Nowhere,
    File(PathBuf),
    Shelf(Box<dyn Shelf>),
}

impl Place {
    /// Whether only this program changes what is kept there, so that it can hold what the user agreed to.
    pub(super) fn keeps_marks(&self) -> bool {
        matches!(self, Place::Shelf(_))
    }

    pub(super) fn read(&self) -> io::Result<Option<Stored>> {
        match self {
            Place::Nowhere => Ok(None),
            Place::File(file) => atomic_write::read_json(file),
            Place::Shelf(shelf) => {
                let content = shelf.read()?;
                let read = |content: Vec<u8>| serde_json::from_slice(&content).map_err(io::Error::other);
                content.map(read).transpose()
            }
        }
    }

    pub(super) fn write(&self, book: &Written<'_>) -> io::Result<()> {
        match self {
            Place::Nowhere => Ok(()),
            Place::File(file) => atomic_write::write_json(file, book),
            Place::Shelf(shelf) => shelf.write(&serde_json::to_vec(book)?),
        }
    }
}
