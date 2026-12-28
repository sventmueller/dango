//! A server's workspace edit, as code actions, renaming and `workspace/applyEdit` bring it (Review C1, R21): its
//! changes keep the order the server gave; every path, also those of file operations, must lie inside the folder once
//! symlinks are resolved, and every version must match the open document's revision (E24), all checked before
//! anything changes. Open files change as one undo step each, closed ones are written as saving writes them; a step
//! that fails ends the edit and the message names the files already changed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::explain::Explain;
use ide_document::{Document, Edit, EditError, New, SaveError, Store, back_to_front, replace_bytes};
use lsp_types::{DocumentChangeOperation, DocumentChanges, OneOf, ResourceOp, TextEdit, Uri, WorkspaceEdit};
use splat_i18n::{t, tf};

mod plan;
use plan::{Plan, rebased};

/// Why a workspace edit was not applied in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// For the user, naming the files already changed.
    pub message: String,
    /// The change that failed, counted in the order the server gave.
    pub index: Option<usize>,
}

impl Failure {
    fn at(index: usize, message: String) -> Failure {
        Failure {
            message,
            index: Some(index),
        }
    }
}

/// Why one change of a workspace edit failed.
#[derive(Debug)]
pub enum StepError {
    /// The editor that shows the file did not take the change, as a read-only one does not.
    Refused(PathBuf),
    /// The file system refused.
    Io {
        /// The file or folder concerned.
        path: PathBuf,
        /// What the system answered.
        error: std::io::Error,
    },
    /// The change named no place in the file's text, or the file may not be changed.
    Edit {
        path: PathBuf,
        /// Why the change did not fit.
        error: EditError,
    },
    /// The changed file could not be written.
    Save { path: PathBuf, error: SaveError },
    /// The editor that shows the file changed since the checks saw it, or closed with changes the edit was meant for.
    Changed(PathBuf),
    /// The user no longer trusts the folder the edit is for.
    Untrusted(PathBuf),
    Trash {
        path: PathBuf,
        /// The system's words for why, already in the user's language.
        why: String,
    },
}

impl Explain for StepError {
    fn explain(&self) -> String {
        let (path, why) = match self {
            StepError::Refused(path) => return tf("{} lässt sich nicht ändern", &[&path.display().to_string()]),
            StepError::Changed(path) => (path, t("Die Datei hat sich inzwischen geändert").to_string()),
            StepError::Untrusted(path) => (path, t("Ordner nicht vertraut").to_string()),
            StepError::Io { path, error } => (path, error.explain()),
            StepError::Edit { path, error } => (path, error.explain()),
            StepError::Save { path, error } => (path, error.explain()),
            StepError::Trash { path, why } => (path, why.clone()),
        };
        format!("{}: {why}", path.display())
    }
}

/// The open editors a workspace edit reaches.
pub trait Editors {
    /// The version the server knows of the document an editor shows for `path`; `None` when none shows it.
    fn version(&self, path: &Path) -> Option<i32>;
    /// Makes `edits` in the editor that shows `path` as one undo step; `None` when none shows it.
    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>>;
    /// Whether the text of `path` is still the one the server was asked about, as far as that is known; asked where its
    /// edit names no version.
    fn unchanged(&self, path: &Path) -> bool {
        let _ = path;
        true
    }
    /// The file or folder `from` is about to move: its editors finish the writes that run and begin no other one.
    fn moving(&mut self, from: &Path) {
        let _ = from;
    }
    /// The file at `from` is at `to` now; its editors follow.
    fn moved(&mut self, from: &Path, to: &Path);
    fn trash(&mut self, path: &Path) -> Result<(), StepError>;
    /// How files below `path` change when it is in the copy of a remote workspace: on its server.
    fn store(&self, path: &Path) -> Option<Arc<dyn Store>> {
        let _ = path;
        None
    }
    /// A file no editor shows was changed: its bytes before and after, `None` when they were not read here, as for a
    /// file changed on a remote workspace's server.
    fn written(&mut self, path: &Path, bytes: Option<(Vec<u8>, Vec<u8>)>) {
        let _ = (path, bytes);
    }
    /// Whether the edit may still change files of `folder`, asked before the checks and before each change.
    fn permitted(&self, folder: &Path) -> Result<(), StepError> {
        let _ = folder;
        Ok(())
    }
}

/// Rewrites each of `paths` with what `wanted` makes of its bytes, if every file can be read and `wanted` has an
/// answer for each: as saving writes a file, and only while it still holds the bytes `wanted` saw. When one is not
/// written, those written before it go back; the failure says why, and names the files that did not. Takes an edit
/// back in the files no editor showed, or brings it back.
pub fn rewrite(paths: &[&Path], wanted: impl Fn(usize, &[u8]) -> Option<Vec<u8>>) -> Result<(), Failure> {
    let failed = |index: usize, error: StepError, left: &[Changed]| {
        Failure::at(index, partial(Path::new(""), &error.explain(), left))
    };
    let mut texts = Vec::with_capacity(paths.len());
    for (index, path) in paths.iter().enumerate() {
        let held = std::fs::read(path).map_err(|error| failed(index, io(path, error), &[]))?;
        let bytes = wanted(index, &held).ok_or_else(|| failed(index, StepError::Changed(path.to_path_buf()), &[]))?;
        texts.push((*path, held, bytes));
    }
    for (index, (path, held, bytes)) in texts.iter().enumerate() {
        let Err(error) = replace_bytes(path, held, bytes) else {
            continue;
        };
        let left: Vec<Changed> = texts[..index]
            .iter()
            .filter(|(path, held, bytes)| {
                replace_bytes(path, bytes, held)
                    .inspect_err(|error| {
                        ide_core::diag::report("putting a file of a failed edit back", format!("{error:?}"));
                    })
                    .is_err()
            })
            .map(|(path, ..)| Changed {
                path: path.to_path_buf(),
                open: false,
            })
            .collect();
        let error = StepError::Save {
            path: path.to_path_buf(),
            error,
        };
        return Err(failed(index, error, &left));
    }
    Ok(())
}

/// One change of a workspace edit.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Edit {
        path: PathBuf,
        version: Option<i32>,
        edits: Vec<TextEdit>,
    },
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        ignore: bool,
    },
    Delete {
        path: PathBuf,
        ignore: bool,
    },
}

/// Applies `edit` to the files under `folder` and to the editors that show them.
pub fn apply(folder: &Path, edit: &WorkspaceEdit, editors: &mut impl Editors) -> Result<(), Failure> {
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let steps = steps(edit)?;
    editors.permitted(&folder).map_err(|error| Failure {
        message: error.explain(),
        index: None,
    })?;
    let planned = check(&folder, steps, editors)?;
    execute(&folder, planned, editors)
}

fn path_of(uri: &Uri, index: usize) -> Result<PathBuf, Failure> {
    crate::uri::to_path(uri).ok_or_else(|| Failure::at(index, format!("{}: {}", t("Keine Datei"), uri.as_str())))
}

/// The changes of `edit` in order: `documentChanges` when the server sent them, which the protocol prefers, else
/// `changes` by path.
fn steps(edit: &WorkspaceEdit) -> Result<Vec<Step>, Failure> {
    let text_edit = |index: usize, document: &lsp_types::TextDocumentEdit| {
        Ok(Step::Edit {
            path: path_of(&document.text_document.uri, index)?,
            version: document.text_document.version,
            edits: document
                .edits
                .iter()
                .map(|one| match one {
                    OneOf::Left(edit) => edit.clone(),
                    OneOf::Right(annotated) => annotated.text_edit.clone(),
                })
                .collect(),
        })
    };
    match &edit.document_changes {
        Some(DocumentChanges::Edits(documents)) => documents
            .iter()
            .enumerate()
            .map(|(index, document)| text_edit(index, document))
            .collect(),
        Some(DocumentChanges::Operations(operations)) => operations
            .iter()
            .enumerate()
            .map(|(index, operation)| match operation {
                DocumentChangeOperation::Edit(document) => text_edit(index, document),
                DocumentChangeOperation::Op(op) => operation_step(index, op),
            })
            .collect(),
        None => {
            let mut steps = edit
                .changes
                .iter()
                .flatten()
                .enumerate()
                .map(|(index, (uri, edits))| {
                    Ok(Step::Edit {
                        path: path_of(uri, index)?,
                        version: None,
                        edits: edits.clone(),
                    })
                })
                .collect::<Result<Vec<Step>, Failure>>()?;
            steps.sort_by(|a, b| first_path(a).cmp(first_path(b)));
            Ok(steps)
        }
    }
}

fn operation_step(index: usize, op: &ResourceOp) -> Result<Step, Failure> {
    Ok(match op {
        ResourceOp::Create(create) => {
            let options = create.options.as_ref();
            Step::Create {
                path: path_of(&create.uri, index)?,
                overwrite: options.and_then(|o| o.overwrite).unwrap_or(false),
                ignore: options.and_then(|o| o.ignore_if_exists).unwrap_or(false),
            }
        }
        ResourceOp::Rename(rename) => {
            let options = rename.options.as_ref();
            Step::Rename {
                from: path_of(&rename.old_uri, index)?,
                to: path_of(&rename.new_uri, index)?,
                overwrite: options.and_then(|o| o.overwrite).unwrap_or(false),
                ignore: options.and_then(|o| o.ignore_if_exists).unwrap_or(false),
            }
        }
        ResourceOp::Delete(delete) => Step::Delete {
            path: path_of(&delete.uri, index)?,
            ignore: delete
                .options
                .as_ref()
                .and_then(|o| o.ignore_if_not_exists)
                .unwrap_or(false),
        },
    })
}

fn first_path(step: &Step) -> &Path {
    match step {
        Step::Edit { path, .. } | Step::Create { path, .. } | Step::Delete { path, .. } => path,
        Step::Rename { from, .. } => from,
    }
}

fn inside(plan: &Plan, folder: &Path, path: &Path, index: usize) -> Result<PathBuf, Failure> {
    plan.resolve(path)
        .filter(|resolved| resolved.starts_with(folder))
        .ok_or_else(|| outside(path, index))
}

/// `path` with its folder resolved but not the last part, so that renaming or deleting a symlink acts on the link.
fn link_inside(plan: &Plan, folder: &Path, path: &Path, index: usize) -> Result<PathBuf, Failure> {
    path.file_name()
        .and_then(|name| Some(plan.resolve(path.parent()?)?.join(name)))
        .filter(|resolved| resolved.starts_with(folder))
        .ok_or_else(|| outside(path, index))
}

fn outside(path: &Path, index: usize) -> Failure {
    Failure::at(
        index,
        tf("{} liegt außerhalb des Ordners", &[&path.display().to_string()]),
    )
}

fn missing(path: &Path, index: usize) -> Failure {
    Failure::at(index, tf("{} gibt es nicht", &[&path.display().to_string()]))
}

fn taken(path: &Path, index: usize) -> Failure {
    Failure::at(index, tf("{} gibt es schon", &[&path.display().to_string()]))
}

/// The steps with resolved paths, each with its index, and without those the server asked to skip; or why the
/// whole edit must not run.
fn check(folder: &Path, steps: Vec<Step>, editors: &impl Editors) -> Result<Vec<(usize, Step)>, Failure> {
    let mut plan = Plan::default();
    let mut planned = vec![];
    for (index, step) in steps.into_iter().enumerate() {
        let step = match step {
            Step::Edit { path, version, edits } => {
                let path = inside(&plan, folder, &path, index)?;
                let origin = plan.origin(&path);
                let open = origin.as_deref().and_then(|path| editors.version(path));
                if open.is_none() && !plan.exists(&path) {
                    return Err(missing(&path, index));
                }
                let fresh = match (version, open) {
                    (Some(wanted), Some(open)) => wanted == open,
                    // gopls names version 0 for a file no editor opened, meaning the file as it is on disk.
                    (Some(0), None) => true,
                    (Some(_), None) => plan.made(&path),
                    (None, _) => origin.is_none_or(|path| editors.unchanged(&path)),
                };
                if !fresh {
                    let message = format!("{}\n{}", t("Die Datei hat sich inzwischen geändert"), path.display());
                    return Err(Failure::at(index, message));
                }
                Step::Edit { path, version, edits }
            }
            Step::Create {
                path,
                overwrite,
                ignore,
            } => {
                let path = inside(&plan, folder, &path, index)?;
                if plan.exists(&path) && !overwrite {
                    if ignore {
                        continue;
                    }
                    return Err(taken(&path, index));
                }
                plan.make(&path);
                Step::Create {
                    path,
                    overwrite,
                    ignore,
                }
            }
            Step::Rename {
                from,
                to,
                overwrite,
                ignore,
            } => {
                let (from, to) = (
                    link_inside(&plan, folder, &from, index)?,
                    link_inside(&plan, folder, &to, index)?,
                );
                if !plan.exists(&from) {
                    return Err(missing(&from, index));
                }
                if plan.exists(&to) && !overwrite && !plan.only_respells(&from, &to) {
                    if ignore {
                        continue;
                    }
                    return Err(taken(&to, index));
                }
                plan.rename(&from, &to);
                Step::Rename {
                    from,
                    to,
                    overwrite,
                    ignore,
                }
            }
            Step::Delete { path, ignore } => {
                let path = link_inside(&plan, folder, &path, index)?;
                if !plan.exists(&path) {
                    if ignore {
                        continue;
                    }
                    return Err(missing(&path, index));
                }
                plan.remove(&path);
                Step::Delete { path, ignore }
            }
        };
        planned.push((index, step));
    }
    Ok(planned)
}

/// A file changed so far, and whether an editor shows it, where undo takes the change back.
struct Changed {
    path: PathBuf,
    open: bool,
}

fn execute(folder: &Path, planned: Vec<(usize, Step)>, editors: &mut impl Editors) -> Result<(), Failure> {
    let mut changed: Vec<Changed> = vec![];
    for (index, step) in planned {
        let ran = editors
            .permitted(folder)
            .and_then(|()| run(&step, editors, &mut changed));
        if let Err(error) = ran {
            return Err(Failure::at(index, partial(folder, &error.explain(), &changed)));
        }
    }
    Ok(())
}

fn note(changed: &mut Vec<Changed>, path: &Path, open: bool) {
    match changed.iter_mut().find(|c| c.path == path) {
        Some(known) => known.open |= open,
        None => changed.push(Changed {
            path: path.to_path_buf(),
            open,
        }),
    }
}

fn run(step: &Step, editors: &mut impl Editors, changed: &mut Vec<Changed>) -> Result<(), StepError> {
    match step {
        Step::Edit { path, edits, .. } => {
            let open = match editors.edit(path, edits) {
                Some(result) => result.map(|()| true)?,
                None => {
                    let store = editors.store(path);
                    let here = store.is_none();
                    let bytes = edit_file(path, edits, store)?.filter(|_| here);
                    editors.written(path, bytes);
                    false
                }
            };
            note(changed, path, open);
        }
        Step::Create {
            path,
            overwrite,
            ignore,
        } => {
            let made = match editors.store(path) {
                Some(store) => create_there(&store, path, *overwrite),
                None => {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|error| io(parent, error))?;
                    }
                    create_empty(path, *overwrite)
                }
            };
            match made {
                Err(StepError::Io { error, .. }) if *ignore && error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Ok(());
                }
                made => made?,
            }
            note(changed, path, false);
        }
        Step::Rename {
            from, to, overwrite, ..
        } => {
            editors.moving(from);
            match editors.store(from) {
                Some(store) => {
                    if let Some(parent) = to.parent() {
                        folders_there(&store, parent)?;
                    }
                    let (source, target) = (from.clone(), to.clone());
                    there(&store, from, move |store| store.rename(&source, &target))?;
                }
                None => {
                    if let Some(parent) = to.parent() {
                        std::fs::create_dir_all(parent).map_err(|error| io(parent, error))?;
                    }
                    let renamed = if *overwrite {
                        std::fs::rename(from, to)
                    } else {
                        ide_core::atomic_write::rename_new(from, to)
                    };
                    renamed.map_err(|error| io(from, error))?;
                }
            }
            editors.moved(from, to);
            for known in changed.iter_mut().filter(|c| c.path.starts_with(from)) {
                known.path = rebased(&known.path, from, to);
            }
            note(changed, to, false);
        }
        Step::Delete { path, .. } => {
            match editors.store(path) {
                Some(store) => {
                    let target = path.clone();
                    there(&store, path, move |store| store.delete(&target))?;
                }
                None => editors.trash(path)?,
            }
            note(changed, path, false);
        }
    }
    Ok(())
}

/// Makes the empty file `path`; one that is there is emptied to `overwrite` it, and else an error.
fn create_empty(path: &Path, overwrite: bool) -> Result<(), StepError> {
    match std::fs::File::create_new(path) {
        Err(error) if overwrite && error.kind() == std::io::ErrorKind::AlreadyExists => {
            let held = std::fs::read(path).map_err(|error| io(path, error))?;
            replace_bytes(path, &held, b"").map_err(|error| StepError::Save {
                path: path.to_path_buf(),
                error,
            })
        }
        made => made.map(drop).map_err(|error| io(path, error)),
    }
}

/// Runs `work` on the queue of `store` and waits for it.
fn there(
    store: &Arc<dyn Store>,
    path: &Path,
    work: impl FnOnce(&dyn Store) -> std::io::Result<()> + Send + 'static,
) -> Result<(), StepError> {
    ide_document::store::queued(store, work)
        .and_then(|done| done)
        .map_err(|error| io(path, error))
}

/// Makes the empty file `path` on the server, with the folders it is in; one that is there is emptied to `overwrite`
/// it, and else an error, as the copy may lack a file the server has.
fn create_there(store: &Arc<dyn Store>, path: &Path, overwrite: bool) -> Result<(), StepError> {
    if let Some(parent) = path.parent() {
        folders_there(store, parent)?;
    }
    let target = path.to_path_buf();
    there(store, path, move |store| match store.create(&target, New::File(b"")) {
        Err(error) if overwrite && error.kind() == std::io::ErrorKind::AlreadyExists => {
            store.write(&target, b"", None).map_err(|error| match error {
                ide_document::StoreError::Changed => std::io::Error::other("changed there"),
                ide_document::StoreError::Io(error) => error,
            })
        }
        other => other,
    })
}

/// Makes the folder `dir` and those it is in on the server where the copy has none.
fn folders_there(store: &Arc<dyn Store>, dir: &Path) -> Result<(), StepError> {
    let missing: Vec<PathBuf> = dir
        .ancestors()
        .take_while(|folder| folder.symlink_metadata().is_err())
        .map(Path::to_path_buf)
        .collect();
    for folder in missing.into_iter().rev() {
        let target = folder.clone();
        there(store, &folder, move |store| match store.create(&target, New::Folder) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        })?;
    }
    Ok(())
}

fn io(path: &Path, error: std::io::Error) -> StepError {
    StepError::Io {
        path: path.to_path_buf(),
        error,
    }
}

/// The message for `error` after `changed` changed already.
fn partial(folder: &Path, error: &str, changed: &[Changed]) -> String {
    if changed.is_empty() {
        return error.to_string();
    }
    let names: Vec<String> = changed
        .iter()
        .map(|c| c.path.strip_prefix(folder).unwrap_or(&c.path).display().to_string())
        .collect();
    let mut message = format!("{error}\n{}", tf("Schon geändert: {}", &[&names.join(", ")]));
    if changed.iter().any(|c| c.open) {
        message.push('\n');
        message.push_str(t("Änderungen an geöffneten Dateien lassen sich je Datei widerrufen."));
    }
    message
}

type BeforeAfter = (Vec<u8>, Vec<u8>);

/// Edits a file no editor shows through the document model, which keeps its encoding and line breaks, and saves it;
/// its bytes before and after as the document read and wrote them, whatever another program does to it meanwhile.
fn edit_file(path: &Path, edits: &[TextEdit], store: Option<Arc<dyn Store>>) -> Result<Option<BeforeAfter>, StepError> {
    let mut document = Document::open(path).map_err(|error| io(path, error))?;
    let before = document.written_bytes();
    let ranges = edits
        .iter()
        .map(|e| (crate::offsets::range(document.text(), e.range), e.new_text.clone()))
        .collect();
    for (range, text) in back_to_front(ranges) {
        document
            .apply(Edit {
                range_utf16: range,
                text,
            })
            .map_err(|error| StepError::Edit {
                path: path.to_path_buf(),
                error,
            })?;
    }
    document.save_through(store).map_err(|error| StepError::Save {
        path: path.to_path_buf(),
        error,
    })?;
    Ok(before.zip(document.written_bytes()))
}

#[cfg(test)]
mod tests;
