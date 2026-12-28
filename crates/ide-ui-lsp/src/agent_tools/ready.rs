//! Getting servers ready for an agent's request: those it needs start as an editor would start them, only in a trusted
//! folder and at most two at a time for all agents, are held by the request for a while, and count as ready once they
//! run and are done with the work they began with, such as indexing. Nothing is installed for an agent.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_agent_core::language::{Cancellation, LanguageError};
use ide_core::diag;
use ide_core::small_file::{self, Links};
use ide_lsp::symbol_search::Planned;
use ide_lsp::{Language, Server, Status, uri};
use ide_ui_common::util::{main_after, spawn_with};

use super::{Inner, LARGEST};
use crate::LspState;
use crate::events::follower;
use crate::held::servers::{Slot, State};
use crate::host;
use crate::languages::{custom_servers, language_of};
use crate::project_symbols::{STARTING_AT_ONCE, planned, starting};
use crate::running::{end_later, slot_at};
use crate::servers::{serves, slot, workspace, workspace_or_new};
use crate::state::Way;

/// How long a request waits for its servers.
const LIMIT: Duration = Duration::from_secs(60);

/// How long until a request looks at its servers again.
pub(super) const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// A server by its language and project root.
pub(super) type Wanted = (Language, PathBuf);

/// The servers of a request that are ready.
#[derive(Default)]
pub(super) struct Ready {
    pub(super) servers: Vec<(Rc<Slot>, Server)>,
    /// Whether others were still starting when the time was up.
    pub(super) starting: bool,
}

/// The servers of a whole project that are ready.
pub(super) struct Project {
    pub(super) folder: PathBuf,
    pub(super) plan: Vec<Planned>,
    pub(super) ready: Ready,
}

pub(super) fn still_starting() -> LanguageError {
    LanguageError::Failed("the language server is still starting or indexing; try again in a moment".into())
}

/// How one server a request needs stands.
enum Stands {
    Ready(Rc<Slot>, Server),
    /// It starts, indexes or waits for its turn to start.
    Starting,
    /// It is missing or failed, or none may run.
    Absent,
}

/// The folder whose servers serve `path`: the innermost trusted one a window has servers for, else the agent's own at
/// `root`; `None` where none may run.
pub(super) fn folder_of(state: &LspState, root: &Path, path: &Path) -> Option<PathBuf> {
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    let served = workspaces
        .iter()
        .map(|workspace| &workspace.root)
        .filter(|folder| path.starts_with(folder) && serves(folder))
        .max_by_key(|folder| folder.components().count());
    match served {
        Some(folder) => Some(folder.clone()),
        None => (path.starts_with(root) && serves(root)).then(|| root.to_path_buf()),
    }
}

/// How the server `wanted` of the window folder `folder` stands at `now`: started if new and no two others start for
/// agents, and held from then on.
fn stands(state: &LspState, folder: &Path, wanted: &Wanted, now: Instant) -> Stands {
    if !serves(folder) {
        return Stands::Absent;
    }
    let (language, root) = wanted;
    let workspace = workspace_or_new(state, folder);
    let is_there = (workspace.slots.borrow().iter()).any(|slot| slot.language == *language && slot.root == *root);
    if !is_there && starts(state) >= STARTING_AT_ONCE {
        return Stands::Starting;
    }
    let (slot, new) = slot_at(state, &workspace, language, root.clone(), &follower(state));
    if new {
        let mut starts = state.agent_starts.borrow_mut();
        starts.push((folder.to_path_buf(), slot.id));
    }
    let stands = match &*slot.state.borrow() {
        State::Finding(_) | State::Installing(_) => Stands::Starting,
        State::Missing(_) | State::InstallFailed(..) | State::Failed(_) => Stands::Absent,
        State::Running(server) => match server.status() {
            Status::Running if slot.settled(now) => Stands::Ready(slot.clone(), server.clone()),
            Status::Running | Status::Starting | Status::Restarting { .. } => Stands::Starting,
            Status::Stopping | Status::Stopped | Status::Failed => Stands::Absent,
        },
    };
    // One that is missing is not held, so that its slot goes and a later request looks for it anew.
    if new || !matches!(stands, Stands::Absent) {
        let mut hold = slot.hold.get();
        hold.ask(now);
        slot.hold.set(hold);
        end_later(state, folder, &slot);
    }
    stands
}

/// How many servers started for agents still start.
fn starts(state: &LspState) -> usize {
    let mut starts = state.agent_starts.borrow_mut();
    starts.retain(|(folder, id)| slot(state, folder, *id).is_some_and(|slot| starting(&slot.state.borrow())));
    starts.len()
}

/// A request waiting for its servers.
struct Waiting {
    way: Way,
    folder: PathBuf,
    wanted: Vec<Wanted>,
    cancel: Cancellation,
    until: Instant,
}

impl Waiting {
    /// What came of the wait at `now`; `None` while it goes on.
    fn over(&self, state: &LspState, now: Instant) -> Option<Result<Ready, LanguageError>> {
        if self.cancel.is_cancelled() {
            return Some(Err(LanguageError::Cancelled));
        }
        let mut ready = Ready::default();
        for wanted in &self.wanted {
            match stands(state, &self.folder, wanted, now) {
                Stands::Ready(slot, server) => ready.servers.push((slot, server)),
                Stands::Starting => ready.starting = true,
                Stands::Absent => {}
            }
        }
        if ready.starting && now < self.until {
            return None;
        }
        Some(match (ready.servers.is_empty(), ready.starting) {
            (false, _) => Ok(ready),
            (true, true) => Err(still_starting()),
            (true, false) => Err(LanguageError::NoServer),
        })
    }

    fn look(self, state: &LspState, then: impl FnOnce(&LspState, Result<Ready, LanguageError>) + Send + 'static) {
        match self.over(state, Instant::now()) {
            Some(answer) => then(state, answer),
            None => {
                let way = self.way.clone();
                main_after(LOOK_AGAIN, move || {
                    way.with(|state| self.look(state, then));
                });
            }
        }
    }
}

/// Hands those of the servers `wanted` in the window folder `folder` that run to `then` once none of them starts any
/// more, or why there is none.
pub(super) fn servers(
    state: &LspState,
    folder: PathBuf,
    wanted: Vec<Wanted>,
    cancel: &Cancellation,
    then: impl FnOnce(&LspState, Result<Ready, LanguageError>) + Send + 'static,
) {
    let waiting = Waiting {
        way: state.way(),
        folder,
        wanted,
        cancel: cancel.clone(),
        until: Instant::now() + LIMIT,
    };
    waiting.look(state, then);
}

/// Hands the main server of the file `path`, as the window names it, to `then` once it is ready, or why there is none.
pub(super) fn file(
    inner: &Inner,
    state: &LspState,
    path: &Path,
    cancel: &Cancellation,
    then: impl FnOnce(&LspState, Result<Ready, LanguageError>) + Send + 'static,
) {
    let served = folder_of(state, &inner.paths.root, path).zip(language_of(state, path));
    let Some((folder, (language, _))) = served else {
        then(state, Err(LanguageError::NoServer));
        return;
    };
    let root = ide_lsp::root(&language, path, &folder);
    servers(state, folder, vec![(language, root)], cancel, then);
}

/// The main servers of the window folder `folder` that run or start and serve files at or below `root`.
pub(super) fn at_work(state: &LspState, folder: &Path, root: &Path) -> Vec<Wanted> {
    let Some(workspace) = workspace(state, folder) else {
        return Vec::new();
    };
    let slots = workspace.slots.borrow();
    let at_work = |slot: &Slot| match &*slot.state.borrow() {
        State::Finding(_) => true,
        State::Running(server) => !matches!(server.status(), Status::Stopping | Status::Stopped | Status::Failed),
        _ => false,
    };
    slots
        .iter()
        .filter(|slot| !slot.language.is_companion() && meets(&slot.root, root) && at_work(slot))
        .map(|slot| (slot.language.clone(), slot.root.clone()))
        .collect()
}

/// Whether one of the folders `a` and `b` holds the other.
fn meets(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Hands the servers of the languages of the agent's whole project to `then` once they are ready, or why there is none;
/// the folder is surveyed for them off the main thread.
pub(super) fn project(
    inner: &Arc<Inner>,
    state: &LspState,
    cancel: &Cancellation,
    then: impl FnOnce(&LspState, Result<Project, LanguageError>) + Send + 'static,
) {
    let root = inner.paths.root.clone();
    let Some(folder) = folder_of(state, &root, &root) else {
        then(state, Err(LanguageError::NoServer));
        return;
    };
    let (custom, copy) = (custom_servers(), host::copy_of(&folder).is_some());
    let (way, cancel) = (state.way(), cancel.clone());
    let started = spawn_with("lsp-agent-survey", then, move |then| {
        let mut plan = planned(&folder, &custom, copy);
        plan.retain(|planned| meets(&planned.root, &root));
        way.soon(move |state| {
            let mut wanted: Vec<Wanted> = plan.iter().map(|p| (p.language.clone(), p.root.clone())).collect();
            // The survey knows no languages of packages, whose servers are taken where they run.
            let running = at_work(state, &folder, &root).into_iter();
            wanted.extend(running.filter(|(language, _)| matches!(language, Language::Packaged(_))));
            servers(state, folder.clone(), wanted, &cancel, move |state, ready| {
                let project = ready.map(|ready| Project { folder, plan, ready });
                then(state, project);
            });
        });
    });
    if let Err((then, why)) = started {
        then(state, Err(LanguageError::Failed(why.0)));
    }
}

/// Runs `then` once the files of `plan` that its `servers` need open to know their project are open there.
pub(super) fn seeded(
    state: &LspState,
    plan: &[Planned],
    servers: &[(Rc<Slot>, Server)],
    then: impl FnOnce(&LspState) + Send + 'static,
) {
    let mut seeds: Vec<(Server, PathBuf, String)> = Vec::new();
    for (slot, server) in servers {
        let planned = plan
            .iter()
            .find(|planned| planned.language == slot.language && planned.root == slot.root);
        for (path, id) in planned.into_iter().flat_map(|planned| &planned.seeds) {
            if !server.is_open(&uri::from_path(path)) {
                seeds.push((server.clone(), path.clone(), id.clone()));
            }
        }
    }
    if seeds.is_empty() {
        then(state);
        return;
    }
    let way = state.way();
    let started = spawn_with("lsp-agent-seed", then, move |then| {
        let read: Vec<_> = seeds
            .into_iter()
            .filter_map(|(server, path, id)| text_of(&path).map(|text| (server, path, id, text)))
            .collect();
        way.soon(move |state| {
            for (server, path, id, text) in &read {
                server.open_borrowed(&uri::from_path(path), id, text);
            }
            then(state);
        });
    });
    if let Err((then, why)) = started {
        ide_ui_common::diag::report("opening files for the agent's language tools", why);
        then(state);
    }
}

/// Reads the file `path` off the main thread and hands its text to `then` on it; `None` where it cannot be read.
pub(super) fn read(state: &LspState, path: PathBuf, then: impl FnOnce(&LspState, Option<String>) + Send + 'static) {
    let way = state.way();
    let started = spawn_with("lsp-agent-read", then, move |then| {
        let text = text_of(&path);
        way.soon(move |state| then(state, text));
    });
    if let Err((then, why)) = started {
        ide_ui_common::diag::report("reading a file for the agent's language tools", why);
        then(state, None);
    }
}

/// The text of the file `path`, if it can be read and is not too large; off the main thread.
pub(super) fn text_of(path: &Path) -> Option<String> {
    ide_core::main_guard::blocking("reading a file for the agent's language tools");
    let read = small_file::read_to_string(path, LARGEST, Links::Follow);
    diag::unless_missing("reading a file for the agent's language tools", path, read)
}

#[cfg(test)]
mod tests;
