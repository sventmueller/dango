//! The registry the AI tabs start their sessions in: the app's server where a launch can cross, a remote machine's
//! for a remote workspace, else the app's own (E291, E434); starts run off the main thread, each on a lane of its own
//! that asks after a start the server still makes (E430, E424).

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use ide_agent_host::reach::{Link, Sleeper, Then, Unreached};
use ide_session::{Command, Driver, Handle, Launch, LaunchError, PathKind, Reply, SessionId, SubscriberId};
use ide_thread::ThreadId;

use super::agents::on_server;
use super::calls::{self, ASK};
use super::hop::{off_main, on_main};
use super::hosts::is_remote;
use super::lane;
use super::remote;
use super::served::Served;
use super::starts::{Started, agent_of, start_there, unclear_start};

/// The registry of the AI tabs.
pub(super) struct Routed {
    pub(super) local: Rc<dyn ide_agent_host::reach::Sessions>,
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

impl ide_agent_host::reach::Sessions for Routed {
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
        let ran = (self.served.back).with(|cx| cx.when_settled(Box::new(move |cx| super::links::ready(cx, then))));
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
            .with(|cx| super::resting::rest(cx, folder, resume))
            .flatten()
    }

    fn end_resting(&self, sleeper: &Sleeper) {
        let Some(there) = self.served.agents.asleep.end(sleeper) else {
            return;
        };
        let client = (self.served.back).with(|cx| {
            (!cx.is_quitting())
                .then(|| super::resting::client(cx, &sleeper.server))
                .flatten()
        });
        if let Some(client) = client.flatten() {
            off_main(move || super::way::Way::end(&*client, there, ASK));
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
        if let Some(why) = self.served.back.with(|cx| cx.outdated()).flatten() {
            return done(Err(LaunchError::Start(why.0)));
        }
        let client = (self.served.back.with(|cx| cx.client()).flatten())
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
            .with(|cx| cx.tab_start(thread.as_deref(), agent_of(&portable), &launch.folder))
            .flatten();
        // An open asked again after its answer did not come goes under the same key, so the server opens one tab (F4).
        let local = thread.clone().map(crate::tabs::Local::Agent);
        let opening = matches!(tab, Some(crate::tabs::TabStart::Open { .. }));
        let key = (local.as_ref().filter(|_| opening))
            .and_then(|local| (self.served.back).with(|cx| cx.open_key(local)))
            .unwrap_or_else(|| format!("start-{}", ThreadId::new()));
        let keys = (key, format!("feed-{}", ThreadId::new()));
        let job: lane::Job = match tab {
            Some(tab) => {
                let back = self.served.back.clone();
                let _ = back.with(|cx| cx.begin());
                let then = on_main(move |(started, entry): super::tabbed::Tabbed| {
                    back.with(|cx| {
                        if let Some(local) = local.filter(|_| opening && open_refused(&started, entry.as_ref())) {
                            cx.open_refused(&local);
                        }
                        cx.began(thread, entry.as_ref());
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
        let quitting = (self.served.back).with(|cx| cx.is_quitting()).unwrap_or(true);
        // A session the server no longer runs is not ended there: its number may name another session now (C16).
        let missing = agents.link_of(session) == Link::Missing;
        let last = (!quitting && !missing)
            .then(|| self.served.back.with(|cx| agents.link(cx, session).ok()).flatten())
            .flatten()
            .map(|(way, id)| -> Box<dyn FnOnce() + Send> { Box::new(move || way.end(id, ASK)) });
        if is_remote(session) {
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
