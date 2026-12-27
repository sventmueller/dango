//! The language servers as every agent's language tools ask them (E361, E582): a request starts the main server of its
//! file if none runs, waits until it is ready, and goes on the main thread to the running servers of the file, the main
//! one first (E140), the file opened there if no editor holds it; a change applies only to the text the server answered
//! for, through the edit path of the editors (E236), and only while the folder is trusted (E22).

mod actions;
mod calls;
mod gather;
mod problems;
mod ready;
mod symbols;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_agent_core::diagnostics::Diagnostic;
use ide_agent_core::language::{
    self as agent, At, Call, Cancellation, Changed, LanguageError, LanguageTools, Location, Reply, Symbol,
};
use ide_core::small_file::{self, Links};
use ide_lsp::lsp_types::{
    DocumentChangeOperation, DocumentChanges, LocationLink, Position, Range, ResourceOp, Uri, WorkspaceEdit,
};
use ide_lsp::{Calls, Language, Server, uri};
use ide_ui_common::disk::RealPaths;
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use crate::LspState;
use crate::chosen::choices;
use crate::held::agent_actions::{Found, Paths, fingerprint};
use crate::held::commands::Asked;
use crate::held::servers::State;
use crate::languages::{beside, language_of};
use crate::servers::{next_id, serves};
use crate::state::Way;

/// The largest file opened on a server for the agent, as for an editor.
const LARGEST: u64 = 16 << 20;

/// The language tools of one project, for one agent.
struct Tools {
    inner: Arc<Inner>,
}

struct Inner {
    /// Tells the code actions this agent listed apart from other agents'.
    owner: u64,
    paths: Arc<Paths>,
    way: Way,
}

/// The language tools of the project at `root`, for an agent; on the main thread, with the crate's `state`.
pub fn agent_language(state: &LspState, root: &Path) -> Arc<dyn LanguageTools> {
    Arc::new(Tools {
        inner: Arc::new(Inner {
            owner: next_id(state),
            paths: Arc::new(Paths {
                root: root.to_path_buf(),
                real_root: RealPaths::default(),
            }),
            way: state.way(),
        }),
    })
}

impl Inner {
    /// Runs `then` on the main thread with the servers of `at`'s file, once its main one is ready; `reply` hears why not
    /// where nothing serves the file or the request was cancelled meanwhile.
    fn on_main<T: Send + 'static>(
        self: &Arc<Self>,
        at: At,
        cancel: &Cancellation,
        reply: Reply<T>,
        then: impl FnOnce(&LspState, Found, Reply<T>) + Send + 'static,
    ) {
        let (inner, cancel) = (self.clone(), cancel.clone());
        self.way.soon(move |state| {
            let (path, there, waiting) = (inner.paths.to_window(&at.path), inner.clone(), cancel.clone());
            ready::file(&inner, state, &path, &waiting, move |state, ready| match ready {
                // The file is read only now, as the agent may write it while its server starts.
                Ok(_) => ready::read(state, at.path.clone(), move |state, read| {
                    there.start(state, &at, read.as_deref(), &cancel, reply, then);
                }),
                Err(error) => reply(Err(error)),
            });
        });
    }

    /// What `on_main` does there, with `read` the text of `at`'s file.
    fn start<T>(
        self: &Arc<Self>,
        state: &LspState,
        at: &At,
        read: Option<&str>,
        cancel: &Cancellation,
        reply: Reply<T>,
        then: impl FnOnce(&LspState, Found, Reply<T>),
    ) {
        if cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        match self.found(state, at, read) {
            Ok(found) => then(state, found, reply),
            Err(error) => reply(Err(error)),
        }
    }

    /// Opens the file `real`, by its real path and with the text `read` on disk, on its running servers in `state` where
    /// no editor holds it.
    fn open(&self, state: &LspState, real: &Path, read: Option<&str>) -> Result<Open, LanguageError> {
        let path = self.paths.to_window(real);
        let (servers, folder) = servers_of(state, &path).ok_or(LanguageError::NoServer)?;
        let uri = uri::from_path(&path);
        let mut new = false;
        for (server, language_id) in &servers {
            let Some(text) = read else { continue };
            // A file the servers hold without an editor catches up with the disk only after the watcher saw it, so a
            // write just before would leave the answer computed for the old text.
            if server.is_borrowed(&uri) && server.text(&uri).as_deref() != Some(text) {
                server.close_borrowed(&uri);
            }
            new |= server.open_borrowed(&uri, language_id, text);
        }
        let servers: Vec<Server> = servers.into_iter().map(|(server, _)| server).collect();
        let text = servers[0].text(&uri).ok_or(LanguageError::NoServer)?;
        Ok(Open {
            servers,
            folder,
            uri,
            text,
            new,
        })
    }

    /// The running servers of `at`'s file in `state` and where the symbol is.
    fn found(self: &Arc<Self>, state: &LspState, at: &At, read: Option<&str>) -> Result<Found, LanguageError> {
        let open = self.open(state, &at.path, read)?;
        let text = open.text;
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
            servers: open.servers,
            folder: open.folder,
            uri: open.uri,
            real: at.path.clone(),
            range: Range::new(Position::new(line, start), Position::new(line, end)),
            fingerprint: fingerprint(&text),
            asked: Asked::now(),
        })
    }
}

/// A file open on its servers.
struct Open {
    /// The running servers, the main one first.
    servers: Vec<Server>,
    /// The window's folder whose servers they are.
    folder: PathBuf,
    uri: Uri,
    /// The text the main server holds.
    text: String,
    /// Whether a server got this text only now.
    new: bool,
}

/// The running servers of `path` in `state`, the main one of the innermost project first, each with its id for the language, and the folder of
/// their window; `None` where none runs or the folder is not trusted.
fn servers_of(state: &LspState, path: &Path) -> Option<(Vec<(Server, String)>, PathBuf)> {
    let (language, language_id) = language_of(state, path)?;
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    let workspace = workspaces
        .iter()
        .filter(|w| path.starts_with(&w.root) && serves(&w.root))
        .max_by_key(|w| w.root.components().count())?;
    let companions = {
        let choices = ide_lsp::Choices {
            emmet: false,
            ..choices(&workspace.root)
        };
        ide_lsp::companions(path, &workspace.root, &choices)
    };
    let beside = beside(state, &workspace.root, path, None, &language_id);
    let id_of = |served: &Language| {
        let other = beside.iter().find(|(language, _)| language == served);
        other.map_or(&language_id, |(_, id)| id).clone()
    };
    let (language, companions, beside) = (&language, &companions, &beside);
    let mut slots = workspace.slots.borrow().clone();
    slots.sort_by_key(|slot| std::cmp::Reverse(slot.root.components().count()));
    let running = |main: bool| {
        slots
            .iter()
            .filter(move |slot| {
                path.starts_with(&slot.root)
                    && if main {
                        slot.language == *language
                    } else {
                        companions.contains(&slot.language)
                            || beside.iter().any(|(language, _)| *language == slot.language)
                    }
            })
            .filter_map(|slot| match &*slot.state.borrow() {
                State::Running(server) => Some((server.clone(), id_of(&slot.language))),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut servers = running(true);
    servers.extend(running(false));
    (!servers.is_empty()).then(|| (servers, workspace.root.clone()))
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

/// The texts the servers hold of the files looked up so far, by their names.
type Texts = BTreeMap<String, Option<String>>;

/// `links` as the agent reads them, each with its line where a server holds the file; on the main thread.
fn places(paths: &Paths, servers: &[Server], links: Vec<(Uri, Position)>) -> Vec<Location> {
    let mut texts = Texts::new();
    links
        .into_iter()
        .filter_map(|(target, position)| place(paths, servers, &mut texts, &target, position))
        .collect()
}

/// `position` in `target` as the agent reads it, with its line where one of `servers` holds the file, which `texts`
/// remembers; `None` where `target` is no file.
fn place(paths: &Paths, servers: &[Server], texts: &mut Texts, target: &Uri, position: Position) -> Option<Location> {
    let path = uri::to_path(target)?;
    let text = texts
        .entry(target.as_str().to_string())
        .or_insert_with(|| servers.iter().find_map(|server| server.text(target)));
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

/// Applies `edit`, which the servers made for the text `found` holds and the editors as they were `asked`, as one undoable
/// step: only while that text is unchanged, every file it touches lies in the project, and each file a server holds without an editor or an editor
/// shows without unsaved changes is still on disk what they hold, and nobody took the call back by then; `then` hears what it changed, on the main thread.
fn apply(
    inner: &Arc<Inner>,
    found: &Arc<Found>,
    edit: &WorkspaceEdit,
    (asked, cancel): (Asked, &Cancellation),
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
    let (way, found, edit) = (inner.way.clone(), found.clone(), edit.clone());
    let cancel = cancel.clone();
    let then = Arc::new(Mutex::new(Some(then)));
    let refused = then.clone();
    let queued = ide_core::lane::DISK.ask(
        move || held.iter().find(|held| !held.on_disk()).map(Held::path),
        move |stale| {
            way.soon(move |state| {
                let Some(then) = take(&then) else { return };
                match stale {
                    _ if cancel.is_cancelled() => then(Err(LanguageError::Cancelled)),
                    None => then(Err(unchecked())),
                    Some(Some(path)) => then(Err(LanguageError::Stale(found.paths.to_real(&path)))),
                    Some(None) if !found.unchanged() => then(Err(LanguageError::Stale(found.real.clone()))),
                    Some(None) => {
                        crate::edits::apply_kept(state, &found.folder, &edit, true, Some(asked), move |applied, _| {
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
        self.inner
            .way
            .soon(move |state| actions::apply(state, &inner, id, run_command, &cancel, reply));
    }

    fn calls(&self, at: At, outgoing: bool, cancel: &Cancellation, reply: Reply<Vec<Call>>) {
        let there = cancel.clone();
        let direction = if outgoing { Calls::Outgoing } else { Calls::Incoming };
        self.inner.on_main(at, cancel, reply, move |_, found, reply| {
            calls::ask(found, direction, &there, reply);
        });
    }

    fn symbols(&self, query: String, cancel: &Cancellation, reply: Reply<Vec<Symbol>>) {
        let (inner, cancel) = (self.inner.clone(), cancel.clone());
        self.inner
            .way
            .soon(move |state| symbols::search(&inner, state, &query, &cancel, reply));
    }

    fn problems(&self, path: Option<PathBuf>, cancel: &Cancellation, reply: Reply<Vec<Diagnostic>>) {
        let (inner, cancel) = (self.inner.clone(), cancel.clone());
        self.inner.way.soon(move |state| match path {
            Some(path) => problems::of_file(&inner, state, path, &cancel, reply),
            None => problems::of_project(&inner, state, &cancel, reply),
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
        Ok(Some(edit)) => apply(inner, found, &edit, (found.asked.clone(), cancel), reply),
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
