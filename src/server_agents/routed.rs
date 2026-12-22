//! The registry the AI tabs start their sessions in: the app's server where a launch can cross, a remote machine's
//! for a remote workspace, else the app's own (E291, E434); starts run off the main thread, each on a lane of its own
//! that asks after a start the server still makes (E430, E424).

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_server::Client;
use ide_session::{
    Command, Driver, Handle, Launch, LaunchError, PathKind, PortableLaunch, Reply, SessionId, SubscriberId,
};
use ide_thread::ThreadId;
use ide_ui_agent::{Link, Sleeper, Then, Unreached};

use super::lane::{self, Step};
use super::served::Served;
use super::{ASK, Opening, calls, on_main, on_server, remote};

/// The start of a session in a server as a worker found it.
pub(super) type Started = (calls::Start, Option<Result<Opening, Unreached>>);

/// The words for a start whose outcome stayed unclear: it is not made again, so no second agent runs (E428).
pub(super) fn unclear_start() -> LaunchError {
    LaunchError::Start(splat_i18n::t("Der Server hat zu lange nicht geantwortet.").to_owned())
}

/// Starts `launch` in `client`'s server under `key`, or joins the session there its `resume` names unless it is one of
/// `known`, and opens a feed under `feed`; `done` hears it. Each ask of the start is one step of the lane that runs it,
/// so one the server still makes is asked after after a pause (E424).
pub(super) fn start_there(
    client: Arc<Client>,
    launch: PortableLaunch,
    known: &HashSet<u64>,
    keys: (String, String),
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    let (key, feed) = keys;
    let Some(resume) = launch.resume.clone() else {
        return start_new(client, launch, (key, feed), done);
    };
    let known = known.clone();
    calls::running_then(Arc::clone(&client), resume, move |running| match running {
        Ok(Some(there)) if !known.contains(&there) => opened_there(client, there, feed, done),
        Ok(_) => start_new(client, launch, (key, feed), done),
        Err(why) => {
            done((calls::Start::from(why), None));
            Step::Done
        }
    })
}

/// Starts `launch` in `client`'s server under the first of `keys`, as [`start_there`] does where none runs yet.
fn start_new(
    client: Arc<Client>,
    launch: PortableLaunch,
    (key, feed): (String, String),
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    let asked = Arc::clone(&client);
    calls::asking_then(
        move || calls::start(&asked, &key, &launch),
        move |outcome| {
            let start = calls::started(outcome);
            match start {
                calls::Start::There(there) => opened_there(client, there, feed, done),
                start => {
                    done((start, None));
                    Step::Done
                }
            }
        },
        calls::ASKS,
    )
}

/// Opens a feed under `feed` on the session `there` in `client`'s server; `done` hears it.
pub(super) fn opened_there(
    client: Arc<Client>,
    there: u64,
    feed: String,
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    calls::opening(
        client,
        move |way| calls::open(way, there, &feed),
        move |opened| {
            if let Err(why) = &opened {
                ide_core::diag::report("server", format!("a found session did not open: {why:?}"));
            }
            done((calls::Start::There(there), Some(opened)));
            Step::Done
        },
    )
}

/// The registry of the AI tabs.
pub(super) struct Routed {
    pub(super) local: Rc<dyn ide_ui_agent::Sessions>,
    pub(super) served: Served,
}

impl Routed {
    /// Starts `launch` in the app's registry since no server took it, which the tab shows (E434).
    fn start_here(&self, launch: Launch, done: Then<Result<SessionId, LaunchError>>) {
        let started = self.local.start(launch);
        if let Ok(session) = started {
            self.served.agents.fallback.borrow_mut().insert(session);
        }
        done(started);
    }

    /// Takes in what a start in the app's server found.
    fn started(&self, launch: Launch, started: Started, done: Then<Result<SessionId, LaunchError>>) {
        match started {
            (calls::Start::There(there), Some(Ok((opened, kind, learned)))) => {
                let session = SessionId::new(there);
                self.served.agents.known.borrow_mut().insert(session);
                self.served.prepare(session, opened, kind, learned);
                done(Ok(session));
            }
            (calls::Start::There(_), _) | (calls::Start::Unclear, _) => done(Err(unclear_start())),
            (calls::Start::Refused(error), _) => done(Err(error)),
            (calls::Start::NotTaken | calls::Start::Mismatch, _) => self.start_here(launch, done),
        }
    }

    /// Starts `launch`, whose folder is a remote workspace's with its stand-ins in `bin`, in the server there.
    fn start_remote(&self, launch: Launch, bin: &std::path::Path, done: Then<Result<SessionId, LaunchError>>) {
        let crosses =
            ide_remote::registry::path_map(&launch.folder).is_some_and(|map| launch.portable_there(&map).is_some());
        if !crosses {
            return done(self.local.start(launch));
        }
        let local = Rc::clone(&self.local);
        let agents = Rc::clone(&self.served.agents);
        let here = move |launch: Launch, done: Then<Result<SessionId, LaunchError>>| {
            let started = local.start(launch);
            if let Ok(session) = started {
                agents.fallback.borrow_mut().insert(session);
            }
            done(started);
        };
        remote::start_then(&self.served.back, launch, bin, done, Box::new(here));
    }
}

impl ide_ui_agent::Sessions for Routed {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        if !on_server(session) {
            return self.local.command(session, command);
        }
        self.served.ask(session, command).ok()
    }

    fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        if !on_server(session) {
            return self.local.ask(session, command);
        }
        self.served.ask(session, command)
    }

    fn ask_then(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: Then<Result<Reply, Unreached>>,
    ) {
        if !on_server(session) {
            return self.local.ask_then(session, command, once, done);
        }
        self.served.ask_then(session, command, once, done);
    }

    fn subscribe_then(&self, session: SessionId, done: Then<Option<(SubscriberId, PathKind)>>) {
        if !on_server(session) {
            return self.local.subscribe_then(session, done);
        }
        self.served.subscribe_then(session, done);
    }

    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        !on_server(session) && self.local.with_local_driver(session, f)
    }

    fn handle(&self, session: SessionId) -> Option<Handle> {
        if !on_server(session) {
            return self.local.handle(session);
        }
        self.served.handle(session)
    }

    fn when_ready(&self, then: Box<dyn FnOnce()>) {
        let ran = (self.served.back).with(|cx| crate::server_link::when_settled(cx, move |cx| super::ready(cx, then)));
        if ran.is_none() {
            ide_core::diag::report("server", "the app context is gone before a tab came back");
        }
    }

    fn keeps(&self, resume: &str) -> bool {
        let known = self.served.agents.known.borrow();
        (self.served.agents.index.find(resume)).is_some_and(|there| !known.contains(&SessionId::new(there)))
    }

    fn rest(&self, folder: &std::path::Path, resume: &str) -> Option<Sleeper> {
        (self.served.back)
            .with(|cx| super::asleep::rest(cx, folder, resume))
            .flatten()
    }

    fn end_resting(&self, sleeper: &Sleeper) {
        let Some(there) = self.served.agents.asleep.end(sleeper) else {
            return;
        };
        let client = (self.served.back).with(|cx| {
            (!crate::session::is_quitting(cx))
                .then(|| super::asleep::client(cx, &sleeper.server))
                .flatten()
        });
        if let Some(client) = client.flatten() {
            crate::server_link::off_main(move || super::way::Way::end(&*client, there, ASK));
        }
    }

    fn outlives_app(&self, session: SessionId) -> bool {
        on_server(session)
    }

    fn link(&self, session: SessionId) -> Link {
        self.served.link(session)
    }

    fn read_again(&self, session: SessionId) {
        if on_server(session) {
            self.served.read_again(session);
        }
    }

    fn runs_once(&self, session: SessionId) -> bool {
        on_server(session) && self.served.runs_once(session)
    }

    fn asks_within(&self, session: SessionId) -> Duration {
        self.served.asks_within(session)
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        self.local.start(launch)
    }

    fn start_then(&self, launch: Launch, done: Then<Result<SessionId, LaunchError>>) {
        if let Some(bin) = ide_remote::registry::bin_for(&launch.folder) {
            return self.start_remote(launch, &bin, done);
        }
        let Some(portable) = launch.portable() else {
            return done(self.local.start(launch));
        };
        // The outdated server may still run the session, which must not start a second time.
        if let Some(why) = self.served.back.with(|cx| cx.server().outdated()).flatten() {
            return done(Err(LaunchError::Start(why.0)));
        }
        let client = (self.served.back.with(|cx| cx.server().client()).flatten())
            .filter(|client| client.can(ide_wire::capability::SESSIONS));
        let Some(client) = client else {
            return self.start_here(launch, done);
        };
        let known: HashSet<u64> = (self.served.agents.known.borrow().iter())
            .map(|session| session.get())
            .collect();
        let routed = Routed {
            local: Rc::clone(&self.local),
            served: self.served.clone(),
        };
        let thread = launch.thread.as_ref().map(|thread| thread.id().to_string());
        let tab = (self.served.back)
            .with(|cx| crate::server_tabs::tab_start(cx, thread.as_deref(), agent_of(&portable), &launch.folder))
            .flatten();
        // An open asked again after its answer did not come goes under the same key, so the server opens one tab (F4).
        let local = thread.clone().map(crate::server_tabs::Local::Agent);
        let opening = matches!(tab, Some(crate::server_tabs::TabStart::Open { .. }));
        let key = (local.as_ref().filter(|_| opening))
            .and_then(|local| (self.served.back).with(|cx| crate::server_tabs::open_key(cx, local)))
            .unwrap_or_else(|| format!("start-{}", ThreadId::new()));
        let keys = (key, format!("feed-{}", ThreadId::new()));
        let job: lane::Job = match tab {
            Some(tab) => {
                let back = self.served.back.clone();
                let _ = back.with(|cx| crate::server_tabs::begin(cx));
                let then = on_main(move |(started, entry): super::tabbed::Tabbed| {
                    back.with(|cx| {
                        if let Some(local) = local.filter(|_| opening && open_refused(&started, entry.as_ref())) {
                            crate::server_tabs::open_refused(cx, &local);
                        }
                        crate::server_tabs::began(cx, thread, entry.as_ref());
                    });
                    routed.started(launch, started, done);
                });
                Box::new(move || super::tabbed::start(client, portable, tab, &known, keys, then))
            }
            None => {
                let then = on_main(move |started: Started| routed.started(launch, started, done));
                Box::new(move || start_there(client, portable, &known, keys, then))
            }
        };
        if lane::alone(job).is_err() {
            ide_core::diag::report("server", "no thread could start a session in the server");
        }
    }

    fn end(&self, session: SessionId) {
        if !on_server(session) {
            self.served.agents.fallback.borrow_mut().remove(&session);
            return self.local.end(session);
        }
        let agents = &self.served.agents;
        agents.known.borrow_mut().insert(session);
        let quitting = (self.served.back)
            .with(|cx| crate::session::is_quitting(cx))
            .unwrap_or(true);
        // A session the server no longer runs is not ended there: its number may name another session now (C16).
        let missing = agents.link_of(session) == Link::Missing;
        let last = (!quitting && !missing)
            .then(|| self.served.back.with(|cx| agents.link(cx, session).ok()).flatten())
            .flatten()
            .map(|(way, id)| -> Box<dyn FnOnce() + Send> { Box::new(move || way.end(id, ASK)) });
        if remote::is_remote(session) {
            agents.hosts.forget(session);
        }
        agents.moved.borrow_mut().remove(&session);
        self.served.forget(session, last);
    }

    fn intervened(&self, session: SessionId) {
        if !on_server(session) {
            self.local.intervened(session);
        }
    }

    fn model_switched(&self, session: SessionId, model: &str) {
        if !on_server(session) {
            self.local.model_switched(session, model);
        }
    }

    fn answered(&self, session: SessionId, request: &str) {
        if !on_server(session) {
            self.local.answered(session, request);
        }
    }
}

/// Whether the server refused an open without a tab, as one whose key named a tab closed since, so the next try opens
/// under a new key.
fn open_refused(started: &Started, entry: Option<&ide_wire::TabEntry>) -> bool {
    entry.is_none() && matches!(started.0, calls::Start::Refused(_))
}

/// The agent the server knows `launch` by, as it names a tab's.
pub(super) fn agent_of(launch: &PortableLaunch) -> &'static str {
    match launch.path {
        ide_session::PortablePath::Claude { .. } => ide_session::agents::CLAUDE,
        ide_session::PortablePath::Codex { .. } => ide_session::agents::CODEX,
        ide_session::PortablePath::OpenCode { .. } => ide_session::agents::OPENCODE_PRESET,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_in_a_server_without_sessions_starts_there_or_is_refused_but_never_joins() {
        let (_dir, _hub, client) = super::super::tests::served("sa-start");
        let launch = ide_session::Launch::new(
            ide_session::AgentPath::Scripted(ide_session::Script::new(Vec::new())),
            std::env::temp_dir(),
            Vec::new(),
            ide_session::UserChoices::default(),
        );
        let Some(portable) = launch.portable() else {
            return;
        };
        let (tell, heard) = std::sync::mpsc::channel();
        let keys = ("start-1".to_owned(), "feed-1".to_owned());
        let step = start_there(client, portable, &HashSet::new(), keys, move |(start, _)| {
            let _ = tell.send(!matches!(start, calls::Start::Unclear));
        });
        super::super::calls::tests::through(step);
        assert_eq!(
            heard.try_recv().ok(),
            Some(true),
            "a server that answers leaves no start unclear"
        );
    }
}
