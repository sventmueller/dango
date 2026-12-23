//! A prompt template of the project as a file to edit: made from the built-in one where the project has none, for a
//! remote workspace on its machine (E207), and never over anything that has its name.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_document::{Checksum, New, Store};
use ide_factory::event::PromptKind;
use ide_factory::prompt;
use ide_factory::workflow::TEMPLATE_DIR;
use ide_leitstand::MainThread;

use crate::{Then, lane};

/// The file of the template `kind` in the project at `root`.
pub fn path(root: &Path, kind: PromptKind) -> PathBuf {
    root.join(TEMPLATE_DIR).join(prompt::template_file(kind))
}

/// Makes the file of the template `kind` in the project at `root` unless there is one, through `store` where the
/// folder is the copy of a remote workspace; `then` hears on the main thread once it can be opened, or why not.
pub fn provide(
    root: &Path,
    store: Option<Arc<dyn Store>>,
    kind: PromptKind,
    mtm: MainThread,
    then: Then<io::Result<()>>,
) {
    let root = root.to_path_buf();
    let theirs = store.clone();
    let work = move || {
        ide_core::main_guard::blocking("writing out a template");
        let text = prompt::default_template(kind);
        match theirs {
            Some(store) => make_there(&*store, &root, kind, text).map_err(explained),
            None => make_here(&path(&root, kind), text),
        }
    };
    let not_run = || Err(explained(io::ErrorKind::Interrupted.into()));
    lane::run(store.as_ref(), work, not_run, mtm, then);
}

fn explained(error: io::Error) -> io::Error {
    io::Error::new(error.kind(), Explained::of(&error))
}

fn make_here(path: &Path, text: &str) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    write_new(path, text)
}

/// Writes `text` as a new file at `path`; a file or a link already there, even one that leads nowhere, is left alone,
/// so a link the project put in place of a template never makes the app write where it leads.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    io::Write::write_all(&mut file, text.as_bytes())
}

fn make_there(store: &dyn Store, root: &Path, kind: PromptKind, text: &str) -> io::Result<()> {
    let path = path(root, kind);
    if path.exists() {
        return Ok(());
    }
    let mut folder = root.to_path_buf();
    for name in Path::new(TEMPLATE_DIR) {
        folder.push(name);
        match store.create(&folder, New::Folder) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
    }
    let made = store.create(&path, New::File(text.as_bytes()));
    if matches!(&made, Err(error) if error.kind() == io::ErrorKind::AlreadyExists) {
        // Nothing over nothing changes no file, but has the store bring the one there into the copy.
        if let Err(ide_document::StoreError::Io(error)) = store.write(&path, b"", Some(Checksum::of(b""))) {
            return Err(error);
        }
    }
    if path.exists() {
        return Ok(());
    }
    made.and(Err(io::ErrorKind::NotFound.into()))
}

#[cfg(test)]
mod tests;
