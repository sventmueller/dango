//! The language tools of one call of an agent, answered on the call's own thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_agent_core::diagnostics::Diagnostic;
use ide_agent_core::language::{
    At, Call, Cancellation, Changed, CodeAction, Entry, LanguageError, LanguageTools, Location, Reply, Symbol, Type,
};
use ide_core::LockRepairing;
use ide_lsp::agent::{self, Lines, failed, spot};
use ide_lsp::keys;
use ide_lsp::lsp_types::{LocationLink, Position, Uri};
use ide_lsp::{Calls, CustomServer, Error, HierarchyItem, Language, Neighbour, Server, Ticket, Types, uri};

use crate::disk::News;
use crate::host::{Claimed, Host, LOOK};
use crate::place::{Place, real};
use crate::servers::{Slot, Stands};

/// How long a call waits for its server to start and to index the project.
const LIMIT: Duration = Duration::from_secs(60);

/// How often a request is sent again that the server broke off as files changed meanwhile, and the code it says so with.
const TRIES: usize = 3;
const MODIFIED: i64 = -32801;

/// Asks a server for places about a symbol.
type AskPlaces = fn(&Server, &Uri, Position, Done<Vec<LocationLink>>) -> Result<Ticket, Error>;

/// Asks a server for the items a hierarchy begins with.
type Prepare = fn(&Server, &Uri, Position, Done<Vec<HierarchyItem>>) -> Result<Ticket, Error>;

/// What a server knows next to one item of a hierarchy.
type Neighbours = Result<Vec<Neighbour>, Error>;

/// Where a server's answer goes.
pub(crate) type Done<T> = Box<dyn FnOnce(Result<T, Error>) + Send>;

/// The language tools for one call; the call is over once they are dropped.
pub struct Tools {
    pub(crate) host: Arc<Host>,
    id: u64,
    pub(crate) place: Place,
    /// Where the agent works, by its real path.
    pub(crate) cwd: PathBuf,
    /// Cancelled with the call, or as an app takes the project over.
    over: Cancellation,
    /// Cancelled only by the agent.
    asked: Cancellation,
    /// The servers the user set up.
    pub(crate) custom: Vec<Arc<CustomServer>>,
    notes: Mutex<Vec<String>>,
}

/// A file on its server, with the place a request is about.
struct Open {
    server: Server,
    uri: Uri,
    at: Position,
}

pub(crate) fn still_starting() -> LanguageError {
    LanguageError::Failed("the language server is still starting or indexing; try again in a moment".into())
}

fn unserved() -> LanguageError {
    LanguageError::Failed("No language server serves this file; search the text instead.".into())
}

fn only_reads() -> LanguageError {
    LanguageError::Failed("This needs the app; without it the language servers only read.".into())
}

impl Drop for Tools {
    fn drop(&mut self) {
        self.host.answered(self.id);
    }
}

impl Host {
    /// The language tools for one call of an agent that works in `cwd` on the open project `project`; the call ends
    /// with `cancel`.
    pub fn tools(self: &Arc<Self>, project: &Path, cwd: &Path, cancel: &Cancellation) -> Result<Tools, Claimed> {
        let (id, place, over) = self.begin(project, cwd, cancel)?;
        let custom = self.around.settings().get(&keys::LANGUAGE_SERVERS);
        Ok(Tools {
            host: Arc::clone(self),
            id,
            place,
            cwd: real(cwd),
            over,
            asked: cancel.clone(),
            custom: custom.into_iter().map(Arc::new).collect(),
            notes: Mutex::default(),
        })
    }
}

impl Tools {
    /// Ends with the call, also as an app takes the project over.
    pub fn over(&self) -> &Cancellation {
        &self.over
    }

    /// Whether an app took the project over while the call ran, so that the app has to answer it.
    pub fn was_taken(&self) -> bool {
        self.over.is_cancelled() && !self.asked.is_cancelled()
    }

    /// What the agent has to know about the answer, such as which part of the project it leaves out.
    pub fn notes(&self) -> Vec<String> {
        self.notes.lock_or_reset("the notes on an answer").clone()
    }

    pub(crate) fn note(&self, note: String) {
        self.notes.lock_or_reset("the notes on an answer").push(note);
    }

    pub(crate) fn forget_notes(&self) {
        self.notes.lock_or_reset("the notes on an answer").clear();
    }

    pub(crate) fn go_on(&self) -> Result<(), LanguageError> {
        if self.over.is_cancelled() {
            return Err(LanguageError::Cancelled);
        }
        Ok(())
    }

    /// The language of `path` with the protocol's name for it.
    pub(crate) fn language(&self, path: &Path) -> Option<(Language, String)> {
        Language::detect(path, &self.custom)
    }

    /// The protocol's name for the language of `path`, if a server of `language` serves it.
    pub(crate) fn id_for(&self, language: &Language, path: &Path) -> Option<String> {
        self.language(path)
            .filter(|(other, _)| other == language)
            .map(|(_, id)| id)
    }

    /// Waits until the server of `slot` is done with what it begins with, at most until `until`.
    pub(crate) fn settled(&self, slot: &Arc<Slot>, until: Instant) -> Result<Server, LanguageError> {
        loop {
            self.go_on()?;
            let now = Instant::now();
            match slot.stands(now) {
                Stands::Ready(server) => return Ok(server),
                Stands::Starting if now < until => std::thread::sleep(LOOK),
                Stands::Starting => return Err(still_starting()),
                Stands::Absent(why) => {
                    self.host.forget(slot);
                    return Err(LanguageError::Failed(why));
                }
                Stands::Ended => return Err(LanguageError::Cancelled),
            }
        }
    }

    /// Tells `server`, that of `slot`, what changed on disk; the server to ask then, which may have started anew.
    pub(crate) fn caught_up(&self, slot: &Arc<Slot>, server: Server, until: Instant) -> Result<Server, LanguageError> {
        let news = {
            let mut disk = slot.disk();
            let Some(disk) = disk.as_mut() else { return Ok(server) };
            // Before the server hears of it, as its lists may come at once.
            let (told, changed) = {
                let mut heard = slot.heard();
                let before = (heard.told, heard.changed);
                heard.tell();
                heard.changed = heard.told;
                before
            };
            let news = disk.catch_up(&server, |path| self.id_for(&slot.language, path));
            if news == News::Nothing {
                let mut heard = slot.heard();
                (heard.told, heard.changed) = (told, changed);
            }
            news
        };
        if news == News::Restarted {
            return self.settled(slot, until);
        }
        Ok(server)
    }

    /// The slot and the ready server of the file `path`, which knows the present files.
    pub(crate) fn serving(&self, path: &Path) -> Result<(Arc<Slot>, Server, String), LanguageError> {
        let (language, id) = self.language(path).ok_or_else(unserved)?;
        let folder = self.place.holding(path);
        let place = Place {
            folder: folder.to_path_buf(),
            ..self.place.clone()
        };
        let root = ide_lsp::root(&language, path, folder);
        let slot = self.host.slot(&place, (&language, &root), &self.over)?;
        let until = Instant::now() + LIMIT;
        let server = self.settled(&slot, until)?;
        let server = self.caught_up(&slot, server, until)?;
        Ok((slot, server, id))
    }

    /// Opens `path` with its present text on `server`, that of `slot`, under the language `id`.
    pub(crate) fn open(&self, slot: &Slot, server: &Server, path: &Path, id: &str) -> Result<(), LanguageError> {
        let mut disk = slot.disk();
        let told = {
            let mut heard = slot.heard();
            let told = heard.told;
            heard.tell();
            told
        };
        let opened = disk.as_mut().and_then(|disk| disk.open(server, path, id));
        if opened != Some(true) {
            slot.heard().told = told;
        }
        opened
            .map(|_| ())
            .ok_or_else(|| LanguageError::Failed(format!("{} cannot be read, or is too large.", path.display())))
    }

    /// The file of `at` open on its server, with the place of the symbol.
    fn found(&self, at: &At) -> Result<Open, LanguageError> {
        let (slot, server, id) = self.serving(&at.path)?;
        self.open(&slot, &server, &at.path, &id)?;
        let uri = uri::from_path(&at.path);
        let text = server.text(&uri).ok_or_else(still_starting)?;
        let at = spot(&text, at)?.start;
        Ok(Open { server, uri, at })
    }

    /// Asks with `start` and waits for the answer, once more where files changed while the server worked on it.
    pub(crate) fn ask<T: Send + 'static>(
        &self,
        start: impl Fn(Done<T>) -> Result<Ticket, Error>,
    ) -> Result<T, LanguageError> {
        let mut tries = TRIES;
        loop {
            tries -= 1;
            match self.ask_once(&start)? {
                Err(Error::Server { code: MODIFIED, .. }) if tries > 0 => {}
                answer => return answer.map_err(|error| failed(&error)),
            }
        }
    }

    fn ask_once<T: Send + 'static>(
        &self,
        start: &impl Fn(Done<T>) -> Result<Ticket, Error>,
    ) -> Result<Result<T, Error>, LanguageError> {
        self.go_on()?;
        let (tell, heard) = channel();
        let started = start(Box::new(move |answer| {
            // Nobody waits any longer once the call is over.
            let _ = tell.send(answer);
        }));
        let ticket = match started {
            Ok(ticket) => ticket,
            Err(error) => return Ok(Err(error)),
        };
        self.over.on_cancel(move || ticket.cancel());
        Ok(heard.recv().unwrap_or(Err(Error::ServerGone)))
    }

    fn places(&self, at: &At, ask: AskPlaces) -> Result<Vec<Location>, LanguageError> {
        let open = self.found(at)?;
        let links = self.ask(|done| ask(&open.server, &open.uri, open.at, done))?;
        let targets = links
            .into_iter()
            .map(|l| (l.target_uri, l.target_selection_range.start));
        Ok(located(&open.server, targets))
    }

    fn used(&self, at: &At) -> Result<Vec<Location>, LanguageError> {
        let open = self.found(at)?;
        let found = self.ask(|done| open.server.references(&open.uri, open.at, true, done))?;
        Ok(located(&open.server, found.into_iter().map(|l| (l.uri, l.range.start))))
    }

    fn said(&self, at: &At) -> Result<Option<String>, LanguageError> {
        let open = self.found(at)?;
        let said = self.ask(|done| open.server.hover(&open.uri, open.at, done))?;
        agent::hover(vec![(0, Ok(said))])
    }

    fn entries(&self, path: &Path) -> Result<Vec<Entry>, LanguageError> {
        let (slot, server, id) = self.serving(path)?;
        self.open(&slot, &server, path, &id)?;
        let uri = uri::from_path(path);
        self.ask(|done| server.document_symbols(&uri, done)).map(agent::outline)
    }

    /// The neighbours of what `prepare` finds at `at`, each item's as `next` asks for them; `nothing` where there is no
    /// item.
    fn neighbours(
        &self,
        at: &At,
        (prepare, nothing): (Prepare, &str),
        next: impl Fn(&Server, &HierarchyItem, Done<Vec<Neighbour>>) -> Result<Ticket, Error>,
    ) -> Result<(Server, Vec<Neighbours>), LanguageError> {
        let open = self.found(at)?;
        let items = self.ask(|done| prepare(&open.server, &open.uri, open.at, done))?;
        if items.is_empty() {
            return Err(LanguageError::Failed(nothing.into()));
        }
        let answers = items
            .iter()
            .map(|item| self.ask_once(&|done| next(&open.server, item, done)));
        let answers = answers.collect::<Result<Vec<_>, _>>()?;
        Ok((open.server, answers))
    }

    fn called(&self, at: &At, direction: Calls) -> Result<Vec<Call>, LanguageError> {
        let prepare: Prepare = |server, uri, at, done| server.prepare_call_hierarchy(uri, at, done);
        let nothing = "the language server knows no function there";
        let (server, answers) = self.neighbours(at, (prepare, nothing), |server, item, done| {
            server.calls(item, direction, done)
        })?;
        let servers = [server];
        let mut lines = Lines::new(&servers);
        agent::calls(answers, |target, start| lines.place(target, start))
    }

    fn related(&self, at: &At, direction: Types) -> Result<Vec<Type>, LanguageError> {
        let prepare: Prepare = |server, uri, at, done| server.prepare_type_hierarchy(uri, at, done);
        let nothing = "the language server knows no type there";
        let (server, answers) = self.neighbours(at, (prepare, nothing), |server, item, done| {
            server.types(item, direction, done)
        })?;
        let servers = [server];
        let mut lines = Lines::new(&servers);
        agent::types(answers, |target, start| lines.place(target, start))
    }
}

/// `targets` as an agent reads them, with the lines of the files `server` holds.
fn located(server: &Server, targets: impl Iterator<Item = (Uri, Position)>) -> Vec<Location> {
    let servers = [server.clone()];
    let mut lines = Lines::new(&servers);
    targets
        .filter_map(|(target, start)| lines.place(&target, start))
        .collect()
}

// The cancellation a request comes with is the tools' own, which every wait here follows.
impl LanguageTools for Tools {
    fn definition(&self, at: At, _: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(self.places(&at, |server, uri, at, done| server.definition(uri, at, done)));
    }

    fn references(&self, at: At, _: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(self.used(&at));
    }

    fn implementations(&self, at: At, _: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(self.places(&at, |server, uri, at, done| server.implementation(uri, at, done)));
    }

    fn type_definition(&self, at: At, _: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(self.places(&at, |server, uri, at, done| server.type_definition(uri, at, done)));
    }

    fn hover(&self, at: At, _: &Cancellation, reply: Reply<Option<String>>) {
        reply(self.said(&at));
    }

    fn calls(&self, at: At, outgoing: bool, _: &Cancellation, reply: Reply<Vec<Call>>) {
        reply(self.called(&at, if outgoing { Calls::Outgoing } else { Calls::Incoming }));
    }

    fn types(&self, at: At, subtypes: bool, _: &Cancellation, reply: Reply<Vec<Type>>) {
        reply(self.related(&at, if subtypes { Types::Subtypes } else { Types::Supertypes }));
    }

    fn outline(&self, path: PathBuf, _: &Cancellation, reply: Reply<Vec<Entry>>) {
        reply(self.entries(&path));
    }

    fn symbols(&self, query: String, _: &Cancellation, reply: Reply<Vec<Symbol>>) {
        reply(self.search(query.trim()));
    }

    fn problems(&self, path: Option<PathBuf>, _: &Cancellation, reply: Reply<Vec<Diagnostic>>) {
        reply(match path {
            Some(path) => self.problems_of(&path),
            None => self.problems_everywhere(),
        });
    }

    fn rename(&self, _: At, _: String, _: &Cancellation, reply: Reply<Changed>) {
        reply(Err(only_reads()));
    }

    fn code_actions(&self, _: At, _: &Cancellation, reply: Reply<Vec<CodeAction>>) {
        reply(Err(only_reads()));
    }

    fn apply_code_action(&self, _: u64, _: bool, _: &Cancellation, reply: Reply<Changed>) {
        reply(Err(only_reads()));
    }

    fn format(&self, _: PathBuf, _: &Cancellation, reply: Reply<Changed>) {
        reply(Err(only_reads()));
    }

    fn move_file(&self, _: PathBuf, _: PathBuf, _: &Cancellation, reply: Reply<Changed>) {
        reply(Err(only_reads()));
    }
}
