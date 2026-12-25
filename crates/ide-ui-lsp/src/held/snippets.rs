//! The snippet files read so far and where those of installed packages are.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use ide_snippets::Library;

#[derive(Default)]
pub(crate) struct Snippets {
    pub(crate) library: Arc<Library>,
    /// The snippet folders and files of installed packages.
    pub(crate) installed: RefCell<Vec<PathBuf>>,
}
