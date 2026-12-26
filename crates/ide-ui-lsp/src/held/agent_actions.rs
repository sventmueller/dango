//! The code actions the own agents listed, each with the file and the text it was offered for.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_lsp::Server;
use ide_lsp::lsp_types::{CodeActionOrCommand, Range, Uri};
use ide_ui_common::disk::RealPaths;

use super::commands::Asked;

/// The project's folder by the two names it goes by.
pub(crate) struct Paths {
    /// As the window names it, which its servers name it by.
    pub(crate) root: PathBuf,
    /// By its real path, which the agent names files by.
    pub(crate) real_root: RealPaths,
}

impl Paths {
    pub(crate) fn real_root(&self) -> PathBuf {
        self.real_root.resolve(&self.root)
    }

    /// `real`, a real path, as the window and its servers name it.
    pub(crate) fn to_window(&self, real: &Path) -> PathBuf {
        match real.strip_prefix(self.real_root()) {
            Ok(rest) => self.root.join(rest),
            Err(_) => real.to_path_buf(),
        }
    }

    /// `path`, as the servers name it, by its real path where it lies in the project.
    pub(crate) fn to_real(&self, path: &Path) -> PathBuf {
        match path.strip_prefix(&self.root) {
            Ok(rest) => self.real_root().join(rest),
            Err(_) => path.to_path_buf(),
        }
    }
}

/// A request's file on the servers that serve it.
pub(crate) struct Found {
    pub(crate) paths: Arc<Paths>,
    /// The running servers, the main one first.
    pub(crate) servers: Vec<Server>,
    /// The window's folder whose servers they are.
    pub(crate) folder: PathBuf,
    pub(crate) uri: Uri,
    /// The file by its real path.
    pub(crate) real: PathBuf,
    /// The symbol, or the whole line.
    pub(crate) range: Range,
    /// The text the servers held when asked.
    pub(crate) fingerprint: u64,
    /// The open editors when asked.
    pub(crate) asked: Asked,
}

impl Found {
    /// Whether the main server still holds the text it was asked about.
    pub(crate) fn unchanged(&self) -> bool {
        self.servers[0]
            .text(&self.uri)
            .is_some_and(|text| fingerprint(&text) == self.fingerprint)
    }
}

pub(crate) fn fingerprint(text: &str) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The code actions the own agents listed last, in the crate's state.
#[derive(Default)]
pub(crate) struct Listed {
    pub(crate) entries: RefCell<Vec<Entry>>,
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) owner: u64,
    pub(crate) id: u64,
    /// The server that offered it.
    pub(crate) server: Server,
    pub(crate) found: Arc<Found>,
    pub(crate) action: CodeActionOrCommand,
}
