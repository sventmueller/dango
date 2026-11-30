//! The files the Ratty Graphics Protocol names by a path beneath `assets` (F223): read from the working directory of
//! the program in front of the session, as Ratty reads them from its own, and then as any file the owner's loader
//! may or may not read (R31).

use std::fs::File;
use std::sync::Arc;

use term_vt::graphics::{Loader, Medium, Pixels};

/// The owner's loader with assets resolved against the program in front of the terminal on `master`.
pub(crate) struct ProgramFiles {
    pub(crate) inner: Arc<dyn Loader>,
    pub(crate) master: File,
}

impl Loader for ProgramFiles {
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
        if medium != Medium::Asset {
            return self.inner.read(medium, name, offset, size);
        }
        let group = crate::sys::foreground_group(&self.master)?;
        let directory = term_base::system::working_directory(group)?;
        let path = directory.join(name);
        self.inner.read(Medium::File, path.to_str()?, offset, size)
    }

    fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
        self.inner.decode(bytes)
    }

    fn covers(&self, c: char) -> Option<bool> {
        self.inner.covers(c)
    }

    fn deadline(&self) -> std::time::Duration {
        self.inner.deadline()
    }
}
