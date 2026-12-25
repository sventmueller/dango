//! Which paired servers answer directly, and the reads that find out (E463): side by side, at most [`PARALLEL`] at a
//! time and one per server, each telling its outcome at once, so a server that is out of reach holds up no other.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ide_companion::{Device, Publication, Snapshot};
use ide_wire_net::Fingerprint;

use super::{Server, record};

/// How many servers are read at once.
const PARALLEL: usize = 4;

/// What a read of the servers tells, in order for each server.
pub(crate) enum Heard {
    /// The server with this certificate answered with this snapshot.
    Answered(Box<Publication>, Fingerprint),
    /// A server did not answer; with the record it answered under before, if it did since the last time it was silent.
    Silent(Option<String>),
    /// Every paired server was tried since launch; this comes once, behind the outcome of each.
    Settled,
}

/// The servers as the reads found them.
pub(crate) struct Routes {
    known: Vec<Answering>,
    paired: Vec<Paired>,
    /// The servers to read, in turn.
    waiting: VecDeque<Server>,
    workers: usize,
    /// Every paired server was tried since launch.
    settled: bool,
    /// Counts the reads' starts and the answers, which tells which came later.
    clock: u64,
    /// The address each server last answered at, by its certificate.
    reached: Vec<(Fingerprint, String)>,
    /// The servers that last said they do not know this iPhone.
    refused: Vec<Fingerprint>,
    /// The servers that last hung up on the app's greeting.
    hung_up: Vec<Fingerprint>,
    /// The servers that last answered that they and the app do not speak the same protocol, with the side to update.
    mismatched: Vec<(Fingerprint, &'static str)>,
    /// The Linux servers, each with the prefix of its ids: they are not in iCloud, so no command reaches them that way.
    direct_only: Vec<(String, Fingerprint)>,
    /// The server each prefix was bound to since launch, from before its answer is noted, so of two that answer first at
    /// once only one gets it.
    bound: Vec<(String, Server)>,
    /// How this iPhone stands with the user's Macs.
    pub(super) own: Option<super::identity::Standing>,
}

/// A server that answered since launch, by the prefix of its ids.
struct Answering {
    prefix: String,
    server: Server,
    /// Whether it did when it was last tried.
    answers: bool,
    at: u64,
}

struct Paired {
    server: Server,
    stage: Stage,
    /// A read of it ended since launch.
    tried: bool,
    /// The record it last answered under.
    record: Option<String>,
}

/// Where a paired server stands in the reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    /// It waits for its turn.
    Queued,
    /// The read that started at `started` runs, and another follows where it was asked for meanwhile.
    Reading {
        started: u64,
        again: bool,
    },
}

impl Stage {
    /// Asks for a read; whether the server has to be queued for it.
    fn ask(&mut self) -> bool {
        match self {
            Stage::Idle => {
                *self = Stage::Queued;
                true
            }
            Stage::Queued => false,
            Stage::Reading { again, .. } => {
                *again = true;
                false
            }
        }
    }

    /// Takes the end of the read that started at `ended`; whether the server has to be queued once more. One forgotten
    /// and paired again during the read has a turn of its own, which this end is not.
    fn release(&mut self, ended: u64) -> bool {
        match *self {
            Stage::Reading { started, again: true } if started == ended => {
                *self = Stage::Queued;
                true
            }
            Stage::Reading { started, again: false } if started == ended => {
                *self = Stage::Idle;
                false
            }
            Stage::Idle | Stage::Queued | Stage::Reading { .. } => false,
        }
    }
}

/// Whether the two are one server, whose name, addresses and key may have changed meanwhile.
fn same(one: &Server, other: &Server) -> bool {
    one.fingerprint() == other.fingerprint()
}

pub(super) fn lock(routes: &Mutex<Routes>) -> MutexGuard<'_, Routes> {
    routes.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Routes {
    pub(super) const fn new() -> Routes {
        Routes {
            known: Vec::new(),
            paired: Vec::new(),
            waiting: VecDeque::new(),
            workers: 0,
            settled: false,
            clock: 0,
            reached: Vec::new(),
            refused: Vec::new(),
            hung_up: Vec::new(),
            mismatched: Vec::new(),
            direct_only: Vec::new(),
            bound: Vec::new(),
            own: None,
        }
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// The server whose ids start with `prefix`, if it answered when it was last tried.
    pub(super) fn route(&self, prefix: &str) -> Option<&Server> {
        (self.known.iter())
            .find(|route| route.prefix == prefix && route.answers)
            .map(|route| &route.server)
    }

    /// Whether `server` answered when it was last tried.
    pub(super) fn connected(&self, server: &Server) -> bool {
        self.known
            .iter()
            .any(|route| same(&route.server, server) && route.answers)
    }

    /// Whether no server with the ids `prefix` answers, rather than that it was not tried yet.
    pub(super) fn silent(&self, prefix: &str) -> bool {
        match self.known.iter().find(|route| route.prefix == prefix) {
            Some(route) => !route.answers,
            None => self.settled,
        }
    }

    /// Whether a server with the ids `prefix` may still turn out to answer, as not all were tried since launch.
    pub(super) fn undecided(&self, prefix: &str) -> bool {
        !self.settled && !self.known.iter().any(|route| route.prefix == prefix)
    }

    /// Notes that `server` answers under `prefix`.
    pub(super) fn answered(&mut self, prefix: String, server: &Server) {
        let at = self.tick();
        self.known
            .retain(|route| route.prefix != prefix && !same(&route.server, server));
        self.known.push(Answering {
            prefix,
            server: server.clone(),
            answers: true,
            at,
        });
    }

    /// The server that answered last under `prefix`.
    pub(super) fn known_as(&self, prefix: &str) -> impl Iterator<Item = &Server> {
        let prefix = prefix.to_owned();
        (self.known.iter())
            .filter(move |route| route.prefix == prefix)
            .map(|route| &route.server)
    }

    /// Binds `prefix` to `server`, if `may` says so of those of `servers` that hold it: in their saved entry, by an answer
    /// since launch, or as a Linux server of an earlier run.
    pub(super) fn bind(
        &mut self,
        prefix: &str,
        server: &Server,
        servers: &[Server],
        may: impl FnOnce(&mut dyn Iterator<Item = &Server>) -> bool,
    ) -> bool {
        let saved = (servers.iter())
            .filter(|known| known.prefix.as_deref() == Some(prefix) || self.is_direct_only(prefix, known));
        let bound = (self.bound.iter())
            .filter(|(known, _)| known == prefix)
            .map(|(_, server)| server);
        if !may(&mut self.known_as(prefix).chain(bound).chain(saved)) {
            return false;
        }
        self.bound
            .retain(|(known, holder)| known != prefix && !same(holder, server));
        self.bound.push((prefix.to_owned(), server.clone()));
        true
    }

    /// Forgets who answered under a prefix it has no right to, as `has_right` says of the server and the prefix.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn keep(&mut self, has_right: impl Fn(&Server, &str) -> bool) {
        self.known.retain(|route| has_right(&route.server, &route.prefix));
        self.bound.retain(|(prefix, server)| has_right(server, prefix));
        let paired = &self.paired;
        self.direct_only.retain(|(prefix, lone)| {
            let mut servers = paired.iter().map(|paired| &paired.server);
            servers.all(|server| server.fingerprint() != *lone || has_right(server, prefix))
        });
    }

    /// The addresses of `server` in the order to try them: the one it last answered at first.
    pub(super) fn addresses(&self, server: &Server) -> Vec<String> {
        let last = (self.reached.iter())
            .find(|(known, _)| *known == server.credentials.fingerprint)
            .map(|(_, address)| address);
        let mut addresses = server.addresses.clone();
        addresses.sort_by_key(|address| Some(address) != last);
        addresses
    }

    /// Notes that `server` answered at `address`.
    pub(super) fn reached(&mut self, server: &Server, address: &str) {
        let fingerprint = server.credentials.fingerprint;
        self.reached.retain(|(known, _)| *known != fingerprint);
        self.reached.push((fingerprint, address.to_owned()));
        self.refused.retain(|refused| *refused != fingerprint);
        self.hung_up.retain(|known| *known != fingerprint);
        self.mismatched.retain(|(known, _)| *known != fingerprint);
    }

    /// Notes that `server` hung up on the greeting, and whether it did the last time too.
    pub(super) fn hung_up_before(&mut self, server: &Server) -> bool {
        let before = self.hung_up.contains(&server.fingerprint());
        if !before {
            self.hung_up.push(server.fingerprint());
        }
        before
    }

    /// Notes that `server` and the app speak no common protocol, with the side to update in `words`.
    pub(super) fn mismatched(&mut self, server: &Server, words: &'static str) {
        self.mismatched.retain(|(known, _)| *known != server.fingerprint());
        self.mismatched.push((server.fingerprint(), words));
    }

    /// Why the server with the ids `prefix` turned the app away when it was last tried, if it did.
    pub(super) fn turned_away(&self, prefix: &str) -> Option<&'static str> {
        let server = self.of_prefix(prefix)?.fingerprint();
        (self.mismatched.iter())
            .find(|(known, _)| *known == server)
            .map(|(_, words)| *words)
            .or_else(|| self.refused.contains(&server).then(super::fit::unpaired))
    }

    /// The paired server with the ids `prefix`, whether it answers or not.
    pub(super) fn of_prefix(&self, prefix: &str) -> Option<&Server> {
        let lone = |server: &Server| self.is_direct_only(prefix, server);
        let paired = (self.paired.iter().map(|paired| &paired.server))
            .filter(|server| server.prefix.as_deref() == Some(prefix) || lone(server));
        self.known_as(prefix).chain(paired).next()
    }

    fn is_direct_only(&self, prefix: &str, server: &Server) -> bool {
        (self.direct_only.iter()).any(|(known, lone)| known == prefix && *lone == server.fingerprint())
    }

    /// Notes that only the direct way leads to `server`, which wrote `snapshot`, if it is a Linux server.
    pub(super) fn note_kind(&mut self, snapshot: &Snapshot, server: Fingerprint) {
        if snapshot.device == Device::Linux
            && let Some(prefix) = snapshot.prefix()
        {
            self.direct_only.retain(|(known, _)| *known != prefix);
            self.direct_only.push((prefix, server));
        }
    }

    /// Notes that only the direct way led to `server` under `prefix` in an earlier run, where this one knows nothing yet.
    pub(super) fn was_direct_only(&mut self, prefix: &str, server: Fingerprint) {
        if !self.direct_only.iter().any(|(known, _)| known == prefix) {
            self.direct_only.push((prefix.to_owned(), server));
        }
    }

    /// Whether every paired server was tried since launch.
    pub(super) fn settled(&self) -> bool {
        self.settled
    }

    /// The paired server with the ids `prefix` if only the direct way leads to it, whether it answers or not.
    pub(super) fn direct_only(&self, prefix: &str) -> Option<&Server> {
        self.of_prefix(prefix)
            .filter(|server| self.is_direct_only(prefix, server))
    }

    /// Whether a server only the direct way leads to did not answer when it was last tried, so it is worth trying again
    /// soon.
    pub(super) fn lost_one(&self) -> bool {
        (self.direct_only.iter()).any(|(prefix, lone)| {
            let mut tried = self.paired.iter().filter(|paired| paired.tried);
            self.route(prefix).is_none() && tried.any(|paired| paired.server.fingerprint() == *lone)
        })
    }

    /// Notes that `server` does not know this iPhone.
    pub(super) fn refused(&mut self, server: &Server) {
        if !self.refused.contains(&server.fingerprint()) {
            self.refused.push(server.fingerprint());
        }
    }

    /// The servers that last said they do not know this iPhone.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn all_refused(&self) -> Vec<Fingerprint> {
        self.refused.clone()
    }

    /// Queues a read of each of `servers`, the paired ones, those that answered last time first, and forgets every
    /// other; how many workers to start for them.
    fn begin(&mut self, servers: &[Server]) -> usize {
        let current = |server: &mut Server| match servers.iter().find(|known| same(known, server)) {
            Some(known) => {
                server.clone_from(known);
                true
            }
            None => false,
        };
        self.paired.retain_mut(|paired| current(&mut paired.server));
        self.known.retain_mut(|route| current(&mut route.server));
        self.bound.retain_mut(|(_, server)| current(server));
        self.waiting.retain_mut(current);
        self.refused
            .retain(|refused| servers.iter().any(|server| server.fingerprint() == *refused));
        let mut first: Vec<&Server> = servers.iter().collect();
        first.sort_by_key(|server| !self.connected(server));
        let mut queued = 0;
        for server in first {
            match self.paired.iter_mut().find(|paired| same(&paired.server, server)) {
                Some(paired) => {
                    if !paired.stage.ask() {
                        continue;
                    }
                }
                None => self.paired.push(Paired {
                    server: server.clone(),
                    stage: Stage::Queued,
                    tried: false,
                    record: None,
                }),
            }
            self.waiting.push_back(server.clone());
            queued += 1;
        }
        let hired = PARALLEL.saturating_sub(self.workers).min(queued);
        self.workers += hired;
        hired
    }

    /// The next server to read and when its read starts, or `None`, with which the worker leaves.
    fn next(&mut self) -> Option<(Server, u64)> {
        let Some(server) = self.waiting.pop_front() else {
            self.workers = self.workers.saturating_sub(1);
            return None;
        };
        let started = self.tick();
        if let Some(paired) = self.paired(&server) {
            paired.stage = Stage::Reading { started, again: false };
        }
        Some((server, started))
    }

    fn paired(&mut self, server: &Server) -> Option<&mut Paired> {
        self.paired.iter_mut().find(|paired| same(&paired.server, server))
    }

    /// Notes what the read of `server` started at `started` found, its ids' prefix and its snapshot, and gives what
    /// that tells; nothing of a server that was forgotten meanwhile.
    fn finish(&mut self, server: &Server, started: u64, found: Option<(Option<String>, Publication)>) -> Option<Heard> {
        self.paired(server)?;
        let Some((prefix, publication)) = found else {
            let mut newer = false;
            for route in self.known.iter_mut().filter(|route| same(&route.server, server)) {
                newer |= route.at > started;
                route.answers = route.at > started;
            }
            let before = self.paired(server).filter(|_| !newer)?.record.take();
            let elsewhere =
                |name: &String| (self.known.iter()).any(|route| route.answers && record(&route.prefix) == *name);
            return Some(Heard::Silent(before.filter(|name| !elsewhere(name))));
        };
        self.note_kind(&publication.snapshot, server.fingerprint());
        if let Some(prefix) = prefix {
            let current = self.paired(server)?.server.clone();
            self.answered(prefix, &current);
        }
        self.paired(server)?.record = Some(publication.record.clone());
        Some(Heard::Answered(Box::new(publication), server.fingerprint()))
    }

    /// Ends the turn of `server` that began at `started` once its outcome was told, or queues it again where it was asked for meanwhile;
    /// whether with it every paired server was tried for the first time.
    fn release(&mut self, server: &Server, started: u64) -> bool {
        let again = self.paired(server).and_then(|paired| {
            paired.tried = true;
            paired.stage.release(started).then(|| paired.server.clone())
        });
        self.waiting.extend(again);
        self.settle()
    }

    fn settle(&mut self) -> bool {
        !self.settled && {
            self.settled = self.paired.iter().all(|paired| paired.tried);
            self.settled
        }
    }
}

/// Reads `servers`, the paired ones, with `read`, which gives a server's ids' prefix and its snapshot if it answers,
/// and hands each outcome to `heard` before that server is read again. Ends once no read of this call is left; a
/// server another call is reading is read once more there.
pub(super) fn read(
    routes: &Mutex<Routes>,
    servers: &[Server],
    read: &(impl Fn(&Server) -> Option<(Option<String>, Publication)> + Sync),
    heard: &(impl Fn(Heard) + Sync),
) {
    let (hired, settled) = {
        let mut routes = lock(routes);
        (routes.begin(servers), routes.settle())
    };
    if settled {
        heard(Heard::Settled);
    }
    std::thread::scope(|scope| {
        for _ in 1..hired {
            let spawned = std::thread::Builder::new()
                .name("companion-read".into())
                .spawn_scoped(scope, || work(routes, read, heard));
            if let Err(error) = spawned {
                eprintln!("companion: one thread less reads the servers: {error}");
                lock(routes).workers -= 1;
            }
        }
        if hired > 0 {
            work(routes, read, heard);
        }
    });
}

/// Reads the servers that wait until none does.
fn work(
    routes: &Mutex<Routes>,
    read: &(impl Fn(&Server) -> Option<(Option<String>, Publication)> + Sync),
    heard: &(impl Fn(Heard) + Sync),
) {
    loop {
        let Some((server, started)) = lock(routes).next() else {
            return;
        };
        let turn = Turn {
            routes,
            server,
            started,
        };
        let found = read(&turn.server);
        let told = lock(routes).finish(&turn.server, started, found);
        if let Some(told) = told {
            heard(told);
        }
        if lock(routes).release(&turn.server, started) {
            heard(Heard::Settled);
        }
    }
}

/// A worker's turn at a server, which a panic ends too, so the server is read again next time.
struct Turn<'a> {
    routes: &'a Mutex<Routes>,
    server: Server,
    started: u64,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let mut routes = lock(self.routes);
            routes.workers = routes.workers.saturating_sub(1);
            routes.release(&self.server, self.started);
        }
    }
}

#[cfg(test)]
mod tests;
