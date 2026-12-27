//! The problems an agent asks for: of one file once the servers had time to check its present text, and of the whole
//! project as they are known. A server does not say when it is done with a file, so its silence does. Servers that check
//! only on a save, as rust-analyzer does with the compiler, are told of one for a file no editor holds.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_agent_core::diagnostics::Diagnostic;
use ide_agent_core::language::{Cancellation, LanguageError, Reply};
use ide_core::LockRepairing;
use ide_lsp::lsp_types::Uri;
use ide_lsp::{Server, Status};
use ide_ui_common::util::main_after;

use super::ready::{self, LOOK_AGAIN, still_starting};
use super::{Inner, failed};
use crate::LspState;
use crate::held::servers::{Slot, State};
use crate::host;
use crate::published::Published;
use crate::servers::workspace;

/// How long the servers must be silent after they published for the present text.
const QUIET: Duration = Duration::from_secs(1);

/// How long they must be silent before a text they published nothing for counts as checked, as some publish nothing
/// where nothing changed.
const SILENT: Duration = Duration::from_secs(3);

/// The longest wait for the problems of one file, once its server is ready.
const LIMIT: Duration = Duration::from_secs(30);

/// Answers with the problems of the file `path`, by its real path.
pub(super) fn of_file(
    inner: &Arc<Inner>,
    state: &LspState,
    path: PathBuf,
    cancel: &Cancellation,
    reply: Reply<Vec<Diagnostic>>,
) {
    let window = inner.paths.to_window(&path);
    let (there, cancelled) = (inner.clone(), cancel.clone());
    ready::file(inner, state, &window, cancel, move |state, ready| match ready {
        Ok(_) => ready::read(state, path.clone(), move |state, read| {
            match Checking::start(&there, state, path, read.as_deref(), cancelled) {
                Ok(checking) => checking.look(state, reply),
                Err(error) => reply(Err(error)),
            }
        }),
        Err(error) => reply(Err(error)),
    });
}

/// Answers with the problems known in the project of `inner`, whose servers start if none runs.
pub(super) fn of_project(inner: &Arc<Inner>, state: &LspState, cancel: &Cancellation, reply: Reply<Vec<Diagnostic>>) {
    let root = &inner.paths.root;
    let Some(folder) = ready::folder_of(state, root, root) else {
        reply(Err(LanguageError::NoServer));
        return;
    };
    let real_root = inner.paths.real_root();
    let answer = move |state: &LspState, ready: Result<ready::Ready, LanguageError>| {
        reply(ready.and_then(|ready| {
            let shared = &state.lsp_diagnostics;
            let published = Published {
                shared,
                root: real_root,
            };
            let found = published.read(None).ok_or(LanguageError::NoServer)?;
            if found.is_empty() && ready.starting {
                return Err(still_starting());
            }
            Ok(found)
        }));
    };
    let running = ready::at_work(state, &folder, root);
    if running.is_empty() {
        ready::project(inner, state, cancel, move |state, project| {
            answer(state, project.map(|project| project.ready));
        });
    } else {
        ready::servers(state, folder, running, cancel, answer);
    }
}

/// When the servers count as done with a text.
struct Silence {
    /// The number the first list for the text has at least.
    from: u64,
    /// The number of the latest list at the last look.
    newest: Option<u64>,
    /// When they last were at work.
    last: Instant,
    until: Instant,
}

/// What a look at the servers' silence finds.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Checked,
    /// The time is up and nothing was published for the present text.
    Late,
}

impl Silence {
    /// What came of the wait at `now`, with the latest list numbered `newest` and the servers `busy` or not; `None`
    /// while it goes on.
    fn over(&mut self, newest: Option<u64>, busy: bool, now: Instant) -> Option<Found> {
        if busy || newest != self.newest {
            self.newest = newest;
            self.last = now;
        }
        let fresh = newest.is_some_and(|number| number >= self.from);
        let enough = if fresh { QUIET } else { SILENT };
        if !busy && now.saturating_duration_since(self.last) >= enough {
            return Some(Found::Checked);
        }
        (now >= self.until).then_some(if fresh { Found::Checked } else { Found::Late })
    }
}

/// The lists asked of servers that do not publish on their own.
#[derive(Default)]
struct Pulls {
    waiting: AtomicUsize,
    failed: Mutex<Option<LanguageError>>,
}

/// The wait for the problems of one file.
struct Checking {
    inner: Arc<Inner>,
    path: PathBuf,
    folder: PathBuf,
    servers: Vec<Server>,
    pulls: Arc<Pulls>,
    silence: Silence,
    cancel: Cancellation,
}

impl Checking {
    /// Opens the file `path`, whose text on disk is `read`, on its servers and has them check it.
    fn start(
        inner: &Arc<Inner>,
        state: &LspState,
        path: PathBuf,
        read: Option<&str>,
        cancel: Cancellation,
    ) -> Result<Checking, LanguageError> {
        if cancel.is_cancelled() {
            return Err(LanguageError::Cancelled);
        }
        let shared = &state.lsp_diagnostics;
        let (before, newest) = (shared.next_number(), shared.newest(&path));
        let open = inner.open(state, &path, read)?;
        let window = inner.paths.to_window(&path);
        // An editor without unsaved changes that holds another text than the disk is about to read it again.
        let behind = read.is_some_and(|read| read != open.text) && !is_dirty(&window);
        let now = Instant::now();
        let checking = Checking {
            inner: inner.clone(),
            path,
            folder: open.folder,
            servers: open.servers,
            pulls: Arc::default(),
            silence: Silence {
                from: if open.new || behind { before } else { 0 },
                newest,
                last: now,
                until: now + LIMIT,
            },
            cancel,
        };
        for server in &checking.servers {
            if server.is_borrowed(&open.uri) {
                server.save(&open.uri);
            }
        }
        checking.pull(state, &open.uri, &window);
        Ok(checking)
    }

    /// The slots of the servers that check the file.
    fn slots(&self, state: &LspState) -> Vec<Rc<Slot>> {
        let Some(workspace) = workspace(state, &self.folder) else {
            return Vec::new();
        };
        let ours = |slot: &Rc<Slot>| match &*slot.state.borrow() {
            State::Running(server) => self.servers.iter().any(|ours| ours.same(server)),
            _ => false,
        };
        workspace
            .slots
            .borrow()
            .iter()
            .filter(|slot| ours(slot))
            .cloned()
            .collect()
    }

    /// Asks the servers that publish nothing on their own for the problems of `uri`, the file `window`.
    fn pull(&self, state: &LspState, uri: &Uri, window: &Path) {
        for slot in self.slots(state) {
            let State::Running(server) = &*slot.state.borrow() else {
                continue;
            };
            if !server.offers("diagnosticProvider", "textDocument/diagnostic") {
                continue;
            }
            self.pulls.waiting.fetch_add(1, Ordering::SeqCst);
            let (way, pulls, window, source) = (state.way(), self.pulls.clone(), window.to_path_buf(), slot.id);
            let asked = server.pull_diagnostics(uri, move |answer| {
                way.soon(move |state| {
                    match answer {
                        Ok(found) => state.lsp_diagnostics.publish_soon(&window, source, found.into()),
                        Err(error) => pulls.failed(&error),
                    }
                    pulls.waiting.fetch_sub(1, Ordering::SeqCst);
                });
            });
            match asked {
                Ok(ticket) => self.cancel.on_cancel(move || ticket.cancel()),
                Err(error) => {
                    self.pulls.failed(&error);
                    self.pulls.waiting.fetch_sub(1, Ordering::SeqCst);
                }
            }
        }
    }

    /// Looks whether the servers are done, now and again until they are, and answers `reply` then.
    fn look(mut self, state: &LspState, reply: Reply<Vec<Diagnostic>>) {
        match self.over(state, Instant::now()) {
            Some(answer) => reply(answer),
            None => {
                let way = self.inner.way.clone();
                main_after(LOOK_AGAIN, move || {
                    way.with(|state| self.look(state, reply));
                });
            }
        }
    }

    fn over(&mut self, state: &LspState, now: Instant) -> Option<Result<Vec<Diagnostic>, LanguageError>> {
        if self.cancel.is_cancelled() {
            return Some(Err(LanguageError::Cancelled));
        }
        let slots = self.slots(state);
        let is = |server: &Server| match server.status() {
            Status::Running => Some(false),
            Status::Starting | Status::Restarting { .. } => Some(true),
            Status::Stopping | Status::Stopped | Status::Failed => None,
        };
        // The main server comes first; without it nobody checks the file any more.
        let main = self.servers.first().filter(|_| !slots.is_empty()).and_then(is);
        let Some(starts) = main else {
            return Some(Err(LanguageError::NoServer));
        };
        let works = slots.iter().any(|slot| !slot.progress.borrow().is_empty());
        let busy = starts || works || self.pulls.waiting.load(Ordering::SeqCst) > 0;
        let shared = &state.lsp_diagnostics;
        let newest = shared.newest(&self.path);
        let found = self.silence.over(newest, busy, now)?;
        let nothing_new = newest.is_none_or(|number| number < self.silence.from);
        let refused = self.pulls.failed.lock_or_reset("a pulled list of problems").take();
        Some(match (found, refused) {
            (_, Some(refused)) if nothing_new => Err(refused),
            (Found::Checked, _) => Ok(shared.about(&self.path)),
            (Found::Late, _) => Err(LanguageError::Failed(
                "the language server is still checking the file; try again in a moment".into(),
            )),
        })
    }
}

impl Pulls {
    fn failed(&self, error: &ide_lsp::Error) {
        *self.failed.lock_or_reset("a pulled list of problems") = Some(failed(error));
    }
}

/// Whether an editor shows the file `path`, as the window names it, with unsaved changes.
fn is_dirty(path: &Path) -> bool {
    let editors = host::all_editors();
    let mut documents = editors.iter().map(|view| view.document());
    documents.any(|document| document.path() == Some(path) && document.is_dirty())
}

#[cfg(test)]
mod tests;
