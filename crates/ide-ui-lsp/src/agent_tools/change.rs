//! Changes an agent makes with the servers' or a formatter's edits: checked against what the servers, the editors and the
//! disk hold, then made through the edit path of the editors (E236).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_agent_core::language::{Cancellation, Changed, LanguageError};
use ide_core::small_file::{self, Links};
use ide_lsp::lsp_types::{DocumentChangeOperation, DocumentChanges, ResourceOp, Uri, WorkspaceEdit};
use ide_lsp::{Server, uri};

use super::{Inner, LARGEST, take};
use crate::held::agent_actions::{Found, Paths};
use crate::held::commands::Asked;
use crate::{LspState, host};

/// Each file `edit` touches, as the servers name it, with how many changes it makes there.
pub(super) fn touched(edit: &WorkspaceEdit) -> Vec<(Uri, usize)> {
    let mut files: Vec<(Uri, usize)> = Vec::new();
    let mut add = |uri: &Uri, count: usize| match files.iter_mut().find(|(u, _)| u == uri) {
        Some((_, n)) => *n += count,
        None => files.push((uri.clone(), count)),
    };
    for (uri, edits) in edit.changes.iter().flatten() {
        add(uri, edits.len());
    }
    match &edit.document_changes {
        Some(DocumentChanges::Edits(edits)) => {
            for edit in edits {
                add(&edit.text_document.uri, edit.edits.len());
            }
        }
        Some(DocumentChanges::Operations(operations)) => {
            for operation in operations {
                match operation {
                    DocumentChangeOperation::Edit(edit) => add(&edit.text_document.uri, edit.edits.len()),
                    DocumentChangeOperation::Op(ResourceOp::Create(create)) => add(&create.uri, 1),
                    DocumentChangeOperation::Op(ResourceOp::Delete(delete)) => add(&delete.uri, 1),
                    DocumentChangeOperation::Op(ResourceOp::Rename(rename)) => {
                        add(&rename.old_uri, 1);
                        add(&rename.new_uri, 1);
                    }
                }
            }
        }
        None => {}
    }
    files
}

/// Applies `edit`, which the servers made for the text `found` holds and the editors as they were `asked`, as
/// [`Change::apply`] does.
pub(super) fn apply(
    inner: &Arc<Inner>,
    found: &Arc<Found>,
    edit: &WorkspaceEdit,
    (asked, cancel): (Asked, &Cancellation),
    then: impl FnOnce(Result<Changed, LanguageError>) + Send + 'static,
) {
    Change::of(found, asked).apply(inner, edit, cancel, then);
}

/// What a change of an agent rests on.
pub(super) struct Change {
    /// The window's folder the change is in.
    pub(super) folder: PathBuf,
    /// The servers that may hold the files it touches.
    pub(super) servers: Vec<Server>,
    /// The file whose text the change was made for, where a server made it.
    pub(super) found: Option<Arc<Found>>,
    /// Files known to be held beside those `servers` and the editors hold.
    pub(super) held: Vec<Held>,
    /// The open editors as the change was asked for.
    pub(super) asked: Asked,
}

impl Change {
    /// What a change rests on that the servers of `found` made for its text, with the editors as they were `asked`.
    pub(super) fn of(found: &Arc<Found>, asked: Asked) -> Change {
        Change {
            folder: found.folder.clone(),
            servers: found.servers.clone(),
            found: Some(found.clone()),
            held: Vec::new(),
            asked,
        }
    }

    /// The file whose text is no longer the one the change was made for.
    fn stale(&self) -> Option<PathBuf> {
        let found = self.found.as_ref().filter(|found| !found.unchanged())?;
        Some(found.real.clone())
    }

    /// Applies `edit` as one undoable step: only while the text it was made for is unchanged, every file it touches lies
    /// in the project, and each file a server holds without an editor or an editor shows without unsaved changes is still
    /// on disk what they hold, and nobody took the call back by then; `then` hears what it changed, on the main thread.
    /// In a remote workspace the files change on its server, never in the copy alone.
    pub(super) fn apply(
        mut self,
        inner: &Arc<Inner>,
        edit: &WorkspaceEdit,
        cancel: &Cancellation,
        then: impl FnOnce(Result<Changed, LanguageError>) + Send + 'static,
    ) {
        if let Some(stale) = self.stale() {
            then(Err(LanguageError::Stale(stale)));
            return;
        }
        let paths = inner.paths.clone();
        let mut files = Vec::new();
        for (uri, count) in touched(edit) {
            let Some(path) = uri::to_path(&uri) else {
                then(Err(LanguageError::Outside(PathBuf::from(uri.as_str()))));
                return;
            };
            if !path.starts_with(&paths.root) {
                then(Err(LanguageError::Outside(paths.to_real(&path))));
                return;
            }
            self.held.extend(Held::of(&self.servers, &uri, &path));
            files.push((paths.to_real(&path), count));
        }
        let held = std::mem::take(&mut self.held);
        let (way, edit, cancel) = (inner.way.clone(), edit.clone(), cancel.clone());
        let then = Arc::new(Mutex::new(Some(then)));
        let refused = then.clone();
        let queued = ide_core::lane::DISK.ask(
            move || held.iter().find(|held| !held.on_disk()).map(Held::path),
            move |stale| {
                way.soon(move |state| {
                    let Some(then) = take(&then) else { return };
                    let refusal = match stale {
                        _ if cancel.is_cancelled() => Some(LanguageError::Cancelled),
                        None => Some(unchecked()),
                        Some(Some(path)) => Some(LanguageError::Stale(paths.to_real(&path))),
                        Some(None) => self
                            .stale()
                            .map(LanguageError::Stale)
                            .or_else(|| out_of_reach(&self.folder)),
                    };
                    match refusal {
                        Some(why) => then(Err(why)),
                        None => self.make(state, &edit, paths, files, then),
                    }
                });
            },
        );
        if queued.is_err()
            && let Some(then) = take(&refused)
        {
            then(Err(unchecked()));
        }
    }

    /// Makes `edit`, which changes `files`, through the edit path of the editors.
    fn make(
        self,
        state: &LspState,
        edit: &WorkspaceEdit,
        paths: Arc<Paths>,
        files: Vec<(PathBuf, usize)>,
        then: impl FnOnce(Result<Changed, LanguageError>) + Send + 'static,
    ) {
        crate::edits::apply_kept(state, &self.folder, edit, true, Some(self.asked), move |applied, _| {
            then(match applied {
                Ok(()) => Ok(Changed {
                    unsaved: unsaved(&paths, &files),
                    files,
                    ..Changed::default()
                }),
                Err(failure) => Err(LanguageError::Failed(failure.message)),
            });
        });
    }
}

/// Those of `files`, by their real paths, whose editor holds changes that are not on disk; on the main thread.
pub(super) fn unsaved(paths: &Paths, files: &[(PathBuf, usize)]) -> Vec<PathBuf> {
    let editors = host::all_editors();
    let is_unsaved = |path: &PathBuf| {
        let shown = paths.to_window(path);
        editors.iter().any(|view| {
            let document = view.document();
            document.path() == Some(shown.as_path()) && document.is_dirty()
        })
    };
    let files = files.iter().map(|(path, _)| path);
    files.filter(|path| is_unsaved(path)).cloned().collect()
}

/// Why nothing in `folder` can change now: it is the copy of a remote workspace that is not open, so that no server
/// takes the change.
fn out_of_reach(folder: &Path) -> Option<LanguageError> {
    (host::is_copy(folder) && host::store(folder).is_none()).then(|| {
        LanguageError::Failed(
            "nothing changed: the project's server is not connected to the app; edit the files with your own tools"
                .into(),
        )
    })
}

fn unchecked() -> LanguageError {
    LanguageError::Failed("the files the change touches could not be compared with the disk".into())
}

/// A file a change touches as the servers or an editor hold it, which must still be on disk what they hold.
pub(super) enum Held {
    /// A server holds it without an editor, with this text.
    Borrowed(PathBuf, String),
    /// An editor shows it without unsaved changes, as it last read it.
    Clean(PathBuf, ide_document::DiskProbe),
}

impl Held {
    /// How `path`, which `uri` names, is held: by an editor without unsaved changes or by one of `servers` without
    /// an editor; `None` for a file with unsaved changes, whose editor takes the change, or that nothing holds.
    fn of(servers: &[Server], uri: &Uri, path: &Path) -> Option<Held> {
        let editors = host::all_editors();
        if let Some(view) = editors.iter().find(|view| view.document().path() == Some(path)) {
            let document = view.document();
            return (!document.is_dirty())
                .then(|| document.disk_probe())
                .flatten()
                .map(|probe| Held::Clean(path.to_path_buf(), probe));
        }
        servers
            .iter()
            .find(|server| server.is_borrowed(uri))
            .and_then(|server| server.text(uri))
            .map(|text| Held::Borrowed(path.to_path_buf(), text))
    }

    pub(super) fn path(&self) -> PathBuf {
        match self {
            Held::Borrowed(path, _) | Held::Clean(path, _) => path.clone(),
        }
    }

    /// Whether the file on disk holds what it is held with; off the main thread.
    pub(super) fn on_disk(&self) -> bool {
        match self {
            Held::Borrowed(path, text) => match small_file::read_to_string(path, LARGEST, Links::Follow) {
                Ok(on_disk) => on_disk == *text,
                Err(error) => {
                    ide_ui_common::diag::report("comparing a file with a language server's text", error);
                    false
                }
            },
            Held::Clean(_, probe) => matches!(
                probe.check(),
                Ok(ide_document::DiskCheck::Unchanged | ide_document::DiskCheck::Touched(_))
            ),
        }
    }
}
