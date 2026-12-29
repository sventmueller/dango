//! One language server for the agents: how it starts, and what it reports while it runs.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use ide_agent_core::diagnostics::Diagnostic;
use ide_core::{Cancel, LockRepairing};
use ide_lsp::agent::{Hold, Settling, diagnostic};
use ide_lsp::lsp_types::{self, NumberOrString, WorkDoneProgress};
use ide_lsp::{Event, Language, Server, Status, uri};

use crate::disk::Disk;
use crate::place::{Place, real};

/// Where a server is, as its slot keeps it.
pub(crate) enum Phase {
    Finding,
    Running(Server),
    /// Why there is none, as an agent reads it.
    Absent(String),
    /// It was ended, or its start called off.
    Ended,
}

/// How a server stands for a request.
pub(crate) enum Stands {
    Ready(Server),
    Starting,
    Absent(String),
    Ended,
}

/// Whether a server sent a list by itself or was asked for it; one kind never replaces the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Origin {
    Pushed,
    Pulled,
}

/// What a server reported.
#[derive(Default)]
pub(crate) struct Heard {
    /// The work it reports, by its token.
    working: BTreeMap<String, String>,
    settling: Settling,
    lists: HashMap<(PathBuf, Origin), (u64, Vec<Diagnostic>)>,
    /// The number of the next list.
    pub(crate) next: u64,
    /// The number the next list had when the server was last told a text or a changed file.
    pub(crate) told: u64,
    /// The same number for a change on disk, and for the last save it was told of.
    pub(crate) changed: u64,
    pub(crate) saved: u64,
    /// What `told` was when the servers were last done with a file, or with the whole project under its root.
    pub(crate) checked: HashMap<PathBuf, u64>,
    /// The last line it wrote before it crashed.
    crashed: Option<String>,
}

impl Heard {
    pub(crate) fn is_working(&self) -> bool {
        !self.working.is_empty()
    }

    /// The server gets a text or hears of a changed file now.
    pub(crate) fn tell(&mut self) {
        self.told = self.next;
    }

    /// From which number on a list is about the present state of `about`.
    pub(crate) fn since(&self, about: &Path) -> u64 {
        match self.checked.get(about) {
            Some(checked) if *checked >= self.told => 0,
            _ => self.told,
        }
    }

    /// The number of the latest list about `file`, or about any file.
    pub(crate) fn newest(&self, file: Option<&Path>) -> Option<u64> {
        let of = self
            .lists
            .iter()
            .filter(|((path, _), _)| file.is_none_or(|file| file == path));
        of.map(|(_, (number, _))| *number).max()
    }

    /// The problems of `file`, or of every file below `folder`.
    pub(crate) fn problems(&self, folder: &Path, file: Option<&Path>) -> Vec<Diagnostic> {
        let wanted = |path: &Path| file.map_or_else(|| path.starts_with(folder), |file| file == path);
        let lists = self.lists.iter().filter(|((path, _), _)| wanted(path));
        let mut problems = Vec::new();
        for ((path, origin), (_, found)) in lists {
            // Some servers send a list and answer with it too.
            let pushed = (*origin == Origin::Pulled)
                .then(|| self.lists.get(&(path.clone(), Origin::Pushed)))
                .flatten();
            let is_twice = |problem: &&Diagnostic| pushed.is_some_and(|(_, pushed)| pushed.contains(problem));
            problems.extend(found.iter().filter(|problem| !is_twice(problem)).cloned());
        }
        problems
    }

    pub(crate) fn publish(&mut self, path: PathBuf, origin: Origin, found: &[lsp_types::Diagnostic]) {
        let found = found.iter().map(|found| diagnostic(&path, found)).collect();
        self.lists.insert((path, origin), (self.next, found));
        self.next += 1;
    }

    fn progressed(&mut self, token: NumberOrString, progress: WorkDoneProgress) {
        let token = match token {
            NumberOrString::Number(number) => number.to_string(),
            NumberOrString::String(text) => text,
        };
        match progress {
            WorkDoneProgress::Begin(begin) => {
                self.settling = self.settling.next(true, Instant::now());
                self.working.insert(token, begin.title);
            }
            WorkDoneProgress::Report(_) => {}
            WorkDoneProgress::End(_) => {
                self.working.remove(&token);
            }
        }
    }

    /// The server starts anew: what it worked on is over, and it begins as one just started.
    fn begin_anew(&mut self) {
        self.working.clear();
        self.settling = Settling::Busy;
        self.lists.clear();
        self.checked.clear();
        self.tell();
        self.changed = self.told;
    }
}

/// A server for one language and project root, and the folder that had it started.
pub(crate) struct Slot {
    pub(crate) place: Place,
    pub(crate) language: Language,
    pub(crate) root: PathBuf,
    phase: Mutex<Phase>,
    heard: Mutex<Heard>,
    /// Its files; none until it starts.
    disk: Mutex<Option<Disk>>,
    hold: Mutex<Hold>,
    /// Asked for once it ends, so that what its start still runs stops.
    pub(crate) over: Cancel,
}

impl Slot {
    pub(crate) fn new(place: Place, language: Language, root: PathBuf) -> Slot {
        Slot {
            place,
            language,
            root,
            phase: Mutex::new(Phase::Finding),
            heard: Mutex::default(),
            disk: Mutex::new(None),
            hold: Mutex::default(),
            over: Cancel::new(),
        }
    }

    pub(crate) fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock_repairing("a language server's phase", |_| {})
    }

    pub(crate) fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock_or_reset("what a language server reported")
    }

    pub(crate) fn disk(&self) -> MutexGuard<'_, Option<Disk>> {
        self.disk.lock_or_reset("the files of a language server")
    }

    /// Looks at the disk as the server is about to.
    pub(crate) fn look(&self) {
        let disk = Disk::new(&self.place.folder, &self.root, &self.language);
        *self.disk() = Some(disk);
    }

    /// An agent asks it at `now`.
    pub(crate) fn ask(&self, now: Instant) {
        self.hold.lock_or_reset("who uses a language server").ask(now);
    }

    /// Whether no agent asked it for so long that it ends.
    pub(crate) fn is_idle(&self, now: Instant) -> bool {
        self.hold.lock_or_reset("who uses a language server").due(now, 0)
    }

    pub(crate) fn server(&self) -> Option<Server> {
        match &*self.phase() {
            Phase::Running(server) => Some(server.clone()),
            _ => None,
        }
    }

    /// Whether the server runs at `now` and is done with the work it began with.
    pub(crate) fn stands(&self, now: Instant) -> Stands {
        let server = match &*self.phase() {
            Phase::Finding => return Stands::Starting,
            Phase::Absent(why) => return Stands::Absent(why.clone()),
            Phase::Ended => return Stands::Ended,
            Phase::Running(server) => server.clone(),
        };
        let mut heard = self.heard();
        match server.status() {
            Status::Running => {
                heard.settling = heard.settling.next(heard.is_working(), now);
                match heard.settling {
                    Settling::Done => Stands::Ready(server),
                    Settling::Busy | Settling::Idle(_) => Stands::Starting,
                }
            }
            Status::Starting | Status::Restarting { .. } => Stands::Starting,
            Status::Stopping | Status::Stopped => Stands::Ended,
            Status::Failed => {
                let why = heard.crashed.clone().unwrap_or_else(|| "it gave no reason".to_owned());
                Stands::Absent(format!("The language server {} crashes: {why}", server.label()))
            }
        }
    }

    /// The server reported `event`.
    pub(crate) fn hear(&self, event: Event) {
        match event {
            Event::Diagnostics { uri, diagnostics, .. } => {
                let Some(path) = uri::to_path(&uri) else { return };
                let path = real(&path);
                self.heard().publish(path, Origin::Pushed, &diagnostics);
            }
            Event::Progress { token, progress } => self.heard().progressed(token, progress),
            Event::Status(Status::Starting) => self.heard().begin_anew(),
            Event::Crashed { stderr, .. } => {
                let mut heard = self.heard();
                heard.working.clear();
                let said = stderr.lines().rev().find(|line| !line.trim().is_empty());
                heard.crashed = said.map(|line| line.trim().to_owned());
            }
            // What asks for the user or changes files is refused by being dropped, as nobody is there.
            _ => {}
        }
    }

    /// The server as an agent reads it.
    pub(crate) fn named(&self) -> String {
        let label = self.server().map(|server| server.label().to_owned());
        let label = label.unwrap_or_else(|| format!("the server for {}", self.language.name()));
        format!("{label} for {}", self.root.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(message: &str) -> lsp_types::Diagnostic {
        lsp_types::Diagnostic {
            message: message.into(),
            ..lsp_types::Diagnostic::default()
        }
    }

    #[test]
    fn lists_of_both_origins_stand_side_by_side_and_count_only_from_the_last_told_text() {
        let mut heard = Heard::default();
        let file = Path::new("/p/a.rs");
        heard.publish(file.into(), Origin::Pushed, &[found("old")]);
        heard.tell();
        assert!(heard.newest(Some(file)) < Some(heard.since(file)));
        heard.publish(file.into(), Origin::Pushed, &[found("types")]);
        heard.publish(file.into(), Origin::Pulled, &[found("names")]);
        assert!(heard.newest(Some(file)) >= Some(heard.since(file)));
        heard.publish(file.into(), Origin::Pulled, &[found("names"), found("types")]);
        let mut said: Vec<_> = heard
            .problems(Path::new("/p"), None)
            .into_iter()
            .map(|p| p.message)
            .collect();
        said.sort();
        assert_eq!(said, ["names", "types"]);
        assert!(heard.problems(Path::new("/q"), None).is_empty());
        heard.checked.insert(file.into(), heard.told);
        assert_eq!(heard.since(file), 0, "nothing changed since it was checked");
    }

    #[test]
    fn a_server_that_starts_anew_has_to_settle_again() {
        let slot = Slot::new(Place::of(Path::new("/p"), Path::new("/p")), Language::Go, "/p".into());
        slot.heard().settling = Settling::Done;
        slot.heard().working.insert("1".into(), "Loading".into());
        slot.hear(Event::Status(Status::Starting));
        assert_eq!(slot.heard().settling, Settling::Busy);
        assert!(!slot.heard().is_working());
    }
}
