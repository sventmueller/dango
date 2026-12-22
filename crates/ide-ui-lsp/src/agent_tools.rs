//! The language servers as the own agent's language tools ask them (E361): the request starts on the main thread with
//! the running servers of the file, the main one first (E140), the file opened there if no editor holds it; a change
//! applies only to the text the server answered for, through the edit path of the editors (E236), and only while the
//! folder is trusted (E22).

mod actions;

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use dispatch2::MainThreadBound;
use ide_agent_core::language::{
    self as agent, At, Cancellation, Changed, LanguageError, LanguageTools, Location, Reply,
};
use ide_core::small_file::{self, Links};
use ide_lsp::lsp_types::{
    DocumentChangeOperation, DocumentChanges, LocationLink, Position, Range, ResourceOp, Uri, WorkspaceEdit,
};
use ide_lsp::{Server, uri};
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use crate::{LspState, State};

pub(crate) use actions::Listed;

/// The largest file opened on a server for the agent, as for an editor (E235).
const LARGEST: u64 = 16 << 20;

/// The language tools of one project, handed to its own agent's workspace.
struct Tools {
    inner: Arc<Inner>,
}

struct Inner {
    /// Tells the code actions this agent listed apart from other agents'.
    owner: u64,
    paths: Arc<Paths>,
    state: MainThreadBound<Rc<LspState>>,
}

/// The project's folder by the two names it goes by.
struct Paths {
    /// As the window names it, which its servers name it by.
    root: PathBuf,
    /// By its real path, which the agent names files by.
    real_root: OnceLock<PathBuf>,
}

/// The language tools of the project at `root`, for the own agent; on the main thread, with the crate's `state`.
pub fn agent_language(state: &Rc<LspState>, root: &Path, mtm: MainThreadMarker) -> Arc<dyn LanguageTools> {
    Arc::new(Tools {
        inner: Arc::new(Inner {
            owner: crate::next_id(state),
            paths: Arc::new(Paths {
                root: root.to_path_buf(),
                real_root: OnceLock::new(),
            }),
            state: MainThreadBound::new(state.clone(), mtm),
        }),
    })
}

impl Paths {
    fn real_root(&self) -> &Path {
        self.real_root
            .get_or_init(|| self.root.canonicalize().unwrap_or_else(|_| self.root.clone()))
    }

    /// `real`, a real path, as the window and its servers name it.
    fn to_window(&self, real: &Path) -> PathBuf {
        match real.strip_prefix(self.real_root()) {
            Ok(rest) => self.root.join(rest),
            Err(_) => real.to_path_buf(),
        }
    }

    /// `path`, as the servers name it, by its real path where it lies in the project.
    fn to_real(&self, path: &Path) -> PathBuf {
        match path.strip_prefix(&self.root) {
            Ok(rest) => self.real_root().join(rest),
            Err(_) => path.to_path_buf(),
        }
    }
}

impl Inner {
    /// Runs `then` on the main thread with the servers of `at`'s file, its text read here first for a server that
    /// does not hold it; `reply` hears why not where nothing serves the file or the request was cancelled meanwhile.
    fn on_main<T: Send + 'static>(
        self: &Arc<Self>,
        at: At,
        cancel: &Cancellation,
        reply: Reply<T>,
        then: impl FnOnce(&LspState, Found, Reply<T>) + Send + 'static,
    ) {
        let read = small_file::read_to_string(&at.path, LARGEST, Links::Follow).ok();
        let (inner, cancel) = (self.clone(), cancel.clone());
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            if cancel.is_cancelled() {
                reply(Err(LanguageError::Cancelled));
                return;
            }
            let state = inner.state.get(mtm).clone();
            match inner.found(&state, &at, read.as_deref()) {
                Ok(found) => then(&state, found, reply),
                Err(error) => reply(Err(error)),
            }
        });
    }

    /// The running servers of `at`'s file in `state` and where the symbol is.
    fn found(self: &Arc<Self>, state: &LspState, at: &At, read: Option<&str>) -> Result<Found, LanguageError> {
        let path = self.paths.to_window(&at.path);
        let (servers, folder, language_id) = servers_of(state, &path).ok_or(LanguageError::NoServer)?;
        let uri = uri::from_path(&path);
        for server in &servers {
            let Some(text) = read else { continue };
            // A file the servers hold without an editor catches up with the disk only after the watcher saw it, so a
            // write just before would leave the answer computed for the old text.
            if server.is_borrowed(&uri) && server.text(&uri).as_deref() != Some(text) {
                server.close_borrowed(&uri);
            }
            if !server.is_open(&uri) {
                server.open_borrowed(&uri, &language_id, text);
            }
        }
        let text = servers[0].text(&uri).ok_or(LanguageError::NoServer)?;
        let line = at.line.saturating_sub(1);
        let line_text = text
            .lines()
            .nth(usize::try_from(line).unwrap_or(usize::MAX))
            .ok_or(LanguageError::NoSymbol)?;
        let (start, end) = match &at.symbol {
            Some(symbol) => agent::locate(line_text, symbol, at.occurrence).ok_or(LanguageError::NoSymbol)?,
            None => (0, u32::try_from(line_text.encode_utf16().count()).unwrap_or(u32::MAX)),
        };
        Ok(Found {
            paths: self.paths.clone(),
            servers,
            folder,
            uri,
            real: at.path.clone(),
            range: Range::new(Position::new(line, start), Position::new(line, end)),
            fingerprint: fingerprint(&text),
        })
    }
}

/// A request's file on the servers that serve it.
struct Found {
    paths: Arc<Paths>,
    /// The running servers, the main one first.
    servers: Vec<Server>,
    /// The window's folder whose servers they are.
    folder: PathBuf,
    uri: Uri,
    /// The file by its real path.
    real: PathBuf,
    /// The symbol, or the whole line.
    range: Range,
    /// The text the servers held when asked.
    fingerprint: u64,
}

impl Found {
    /// Whether the main server still holds the text it was asked about.
    fn unchanged(&self) -> bool {
        self.servers[0]
            .text(&self.uri)
            .is_some_and(|text| fingerprint(&text) == self.fingerprint)
    }
}

/// The running servers of `path` in `state`, the main one first, the folder of their window and the document's
/// language id; `None` where none runs or the folder is not trusted.
fn servers_of(state: &LspState, path: &Path) -> Option<(Vec<Server>, PathBuf, String)> {
    let (language, language_id) = crate::language_of(path)?;
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    let workspace = workspaces
        .iter()
        .filter(|w| path.starts_with(&w.root) && crate::serves(&w.root))
        .max_by_key(|w| w.root.components().count())?;
    let companions = ide_lsp::companions(path, &workspace.root, false);
    let (language, companions) = (&language, &companions);
    let slots = workspace.slots.borrow();
    let running = |main: bool| {
        slots
            .iter()
            .filter(move |slot| {
                path.starts_with(&slot.root)
                    && if main {
                        slot.language == *language
                    } else {
                        companions.contains(&slot.language)
                    }
            })
            .filter_map(|slot| match &*slot.state.borrow() {
                State::Running(server) => Some(server.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut servers = running(true);
    servers.extend(running(false));
    (!servers.is_empty()).then(|| (servers, workspace.root.clone(), language_id))
}

fn fingerprint(text: &str) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Starts `start` on the first of `servers` that offers it; the error of the last when none does.
fn first_offering(
    servers: &[Server],
    cancel: &Cancellation,
    mut start: impl FnMut(&Server) -> Result<ide_lsp::Ticket, ide_lsp::Error>,
) -> Result<(), LanguageError> {
    let mut last = None;
    for server in servers {
        match start(server) {
            Ok(ticket) => {
                cancel.on_cancel(move || ticket.cancel());
                return Ok(());
            }
            Err(error @ ide_lsp::Error::Unsupported(_)) => last = Some(error),
            Err(error) => return Err(failed(&error)),
        }
    }
    Err(last.map_or(LanguageError::NoServer, |error| failed(&error)))
}

fn failed(error: &ide_lsp::Error) -> LanguageError {
    match error {
        ide_lsp::Error::Cancelled => LanguageError::Cancelled,
        other => LanguageError::Failed(other.to_string()),
    }
}

/// `links` as the agent reads them, each with its line where a server holds the file; on the main thread.
fn places(paths: &Paths, servers: &[Server], links: Vec<(Uri, Position)>) -> Vec<Location> {
    let mut texts: BTreeMap<String, Option<String>> = BTreeMap::new();
    links
        .into_iter()
        .filter_map(|(target, position)| {
            let path = uri::to_path(&target)?;
            let text = texts
                .entry(target.as_str().to_string())
                .or_insert_with(|| servers.iter().find_map(|server| server.text(&target)));
            let line = text.as_deref().and_then(|text| {
                text.lines()
                    .nth(usize::try_from(position.line).ok()?)
                    .map(str::to_string)
            });
            Some(Location {
                path: paths.to_real(&path),
                line: position.line.saturating_add(1),
                utf16: position.character,
                text: line,
            })
        })
        .collect()
}

/// `answer`, places the servers of `found` named, as the agent reads them.
fn located(
    found: &Found,
    answer: Result<Vec<(Uri, Position)>, ide_lsp::Error>,
) -> Result<Vec<Location>, LanguageError> {
    answer
        .map(|links| places(&found.paths, &found.servers, links))
        .map_err(|error| failed(&error))
}

/// What a server's answer goes to: once, whichever server answers.
type Done<A> = Box<dyn FnOnce(Result<A, ide_lsp::Error>) + Send>;

/// Asks the first server of `found` that offers it with `start`; `answered` takes its answer to `reply` on the main
/// thread.
fn ask_first<A: Send + 'static, T: Send + 'static>(
    found: Found,
    cancel: &Cancellation,
    reply: Reply<T>,
    start: impl Fn(&Server, &Uri, Position, Done<A>) -> Result<ide_lsp::Ticket, ide_lsp::Error>,
    answered: impl FnOnce(&Arc<Found>, Result<A, ide_lsp::Error>, Reply<T>) + Send + 'static,
) {
    let found = Arc::new(found);
    let pending = Arc::new(Mutex::new(Some((reply, answered))));
    let started = first_offering(&found.servers, cancel, |server| {
        let (pending, there) = (pending.clone(), found.clone());
        let done: Done<A> = Box::new(move |answer| {
            if let Some((reply, answered)) = take(&pending) {
                main_soon(move || answered(&there, answer, reply));
            }
        });
        start(server, &found.uri, found.range.start, done)
    });
    if let (Err(error), Some((reply, _))) = (started, take(&pending)) {
        reply(Err(error));
    }
}

/// Each file `edit` touches, as the servers name it, with how many changes it makes there.
fn touched(edit: &WorkspaceEdit) -> Vec<(Uri, usize)> {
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

/// Applies `edit`, which the servers made for the text `found` holds, as one undoable step: only while that text is
/// unchanged, every file it touches lies in the project, and each file a server holds without an editor or an editor
/// shows without unsaved changes is still on disk what they hold; `then` hears what it changed, on the main thread.
fn apply(
    inner: &Arc<Inner>,
    found: &Arc<Found>,
    edit: &WorkspaceEdit,
    then: impl FnOnce(Result<Changed, LanguageError>) + Send + 'static,
) {
    if !found.unchanged() {
        then(Err(LanguageError::Stale(found.real.clone())));
        return;
    }
    let paths = &found.paths;
    let mut files = Vec::new();
    let mut held = Vec::new();
    for (uri, count) in touched(edit) {
        let Some(path) = uri::to_path(&uri) else {
            then(Err(LanguageError::Outside(PathBuf::from(uri.as_str()))));
            return;
        };
        if !path.starts_with(&paths.root) {
            then(Err(LanguageError::Outside(paths.to_real(&path))));
            return;
        }
        held.extend(Held::of(&found.servers, &uri, &path));
        files.push((paths.to_real(&path), count));
    }
    let (inner, found, edit) = (inner.clone(), found.clone(), edit.clone());
    let then = Arc::new(Mutex::new(Some(then)));
    let refused = then.clone();
    let queued = ide_core::lane::DISK.ask(
        move || held.iter().find(|held| !held.on_disk()).map(Held::path),
        move |stale| {
            main_soon(move || {
                let (Some(mtm), Some(then)) = (MainThreadMarker::new(), take(&then)) else {
                    return;
                };
                match stale {
                    None => then(Err(unchecked())),
                    Some(Some(path)) => then(Err(LanguageError::Stale(found.paths.to_real(&path)))),
                    Some(None) if !found.unchanged() => then(Err(LanguageError::Stale(found.real.clone()))),
                    Some(None) => {
                        let state = inner.state.get(mtm).clone();
                        crate::edits::apply_workspace_edit(&state, &found.folder, &edit, move |applied| {
                            then(match applied {
                                Ok(()) => Ok(Changed {
                                    files,
                                    ..Changed::default()
                                }),
                                Err(failure) => Err(LanguageError::Failed(failure.message)),
                            });
                        });
                    }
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

fn unchecked() -> LanguageError {
    LanguageError::Failed("the files the change touches could not be compared with the disk".into())
}

/// A file a change touches as the servers or an editor hold it, which must still be on disk what they hold.
enum Held {
    /// A server holds it without an editor, with this text.
    Borrowed(PathBuf, String),
    /// An editor shows it without unsaved changes, as it last read it.
    Clean(PathBuf, ide_document::DiskProbe),
}

impl Held {
    /// How `path`, which `uri` names, is held: by an editor without unsaved changes or by one of `servers` without
    /// an editor; `None` for a file with unsaved changes, whose editor takes the change, or that nothing holds.
    fn of(servers: &[Server], uri: &Uri, path: &Path) -> Option<Held> {
        let editors = crate::host::all_editors();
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

    fn path(&self) -> PathBuf {
        match self {
            Held::Borrowed(path, _) | Held::Clean(path, _) => path.clone(),
        }
    }

    /// Whether the file on disk holds what it is held with; off the main thread.
    fn on_disk(&self) -> bool {
        match self {
            Held::Borrowed(path, text) => {
                small_file::read_to_string(path, LARGEST, Links::Follow).ok().as_ref() == Some(text)
            }
            Held::Clean(_, probe) => matches!(
                probe.check(),
                Ok(ide_document::DiskCheck::Unchanged | ide_document::DiskCheck::Touched(_))
            ),
        }
    }
}

impl LanguageTools for Tools {
    fn definition(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<Location>>) {
        let there = cancel.clone();
        self.inner.on_main(at, cancel, reply, move |_, found, reply| {
            ask_first(
                found,
                &there,
                reply,
                |server, uri, position, done| {
                    server.definition(uri, position, move |answer| {
                        done(answer.map(|links: Vec<LocationLink>| {
                            links
                                .into_iter()
                                .map(|l| (l.target_uri, l.target_selection_range.start))
                                .collect()
                        }));
                    })
                },
                |found, answer, reply| reply(located(found, answer)),
            );
        });
    }

    fn references(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<Location>>) {
        let there = cancel.clone();
        self.inner.on_main(at, cancel, reply, move |_, found, reply| {
            ask_first(
                found,
                &there,
                reply,
                |server, uri, position, done| {
                    server.references(uri, position, true, move |answer| {
                        done(answer.map(|places| places.into_iter().map(|l| (l.uri, l.range.start)).collect()));
                    })
                },
                |found, answer, reply| reply(located(found, answer)),
            );
        });
    }

    fn rename(&self, at: At, new_name: String, cancel: &Cancellation, reply: Reply<Changed>) {
        let (there, inner) = (cancel.clone(), self.inner.clone());
        self.inner.on_main(at, cancel, reply, move |_, found, reply| {
            let cancelled = there.clone();
            ask_first(
                found,
                &there,
                reply,
                |server, uri, position, done| server.rename(uri, position, &new_name, done),
                move |found, answer, reply| renamed(&inner, found, &cancelled, answer, reply),
            );
        });
    }

    fn code_actions(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<agent::CodeAction>>) {
        let (there, inner) = (cancel.clone(), self.inner.clone());
        self.inner.on_main(at, cancel, reply, move |state, found, reply| {
            actions::list(&inner, state, found, &there, reply);
        });
    }

    fn apply_code_action(&self, id: u64, run_command: bool, cancel: &Cancellation, reply: Reply<Changed>) {
        let (inner, cancel) = (self.inner.clone(), cancel.clone());
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let state = inner.state.get(mtm).clone();
            actions::apply(&state, &inner, id, run_command, &cancel, reply);
        });
    }
}

/// The server answered a rename with `answer`: its edit applies, on the main thread.
fn renamed(
    inner: &Arc<Inner>,
    found: &Arc<Found>,
    cancel: &Cancellation,
    answer: Result<Option<WorkspaceEdit>, ide_lsp::Error>,
    reply: Reply<Changed>,
) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    if cancel.is_cancelled() {
        reply(Err(LanguageError::Cancelled));
        return;
    }
    match answer {
        Ok(Some(edit)) => apply(inner, found, &edit, reply),
        Ok(None) => reply(Err(LanguageError::NoSymbol)),
        Err(error) => reply(Err(failed(&error))),
    }
}

/// The reply a request holds until its first answer.
fn take<T>(reply: &Mutex<Option<T>>) -> Option<T> {
    use ide_core::LockRepairing;
    reply.lock_or_reset("a language tool's reply").take()
}

#[cfg(test)]
mod tests;
