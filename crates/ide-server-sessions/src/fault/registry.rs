//! The registry the harness's tabs reach the server's sessions through: what `Served` and `Routed` do in the app,
//! over the same mirrors, lanes, calls and starts (`mirror`, `lane`, `calls`, `tabbed`, `starts::start_there`), with
//! the answers handed back on the test's thread by the [`Pump`] instead of the main thread; an agent tab of a
//! workspace the server keeps starts as the server's tab (E437), under the key its thread makes (F4).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::{Link, Then, Unreached};
use ide_session::{Command, Driver, Handle, Launch, LaunchError, PathKind, Reply, SessionId, SubscriberId};
use ide_thread::ThreadId;

use super::super::lane::{self, Step};
use super::super::mirror::Mirror;
use super::super::starts::{self, Started};
use super::super::way::Way;
use super::super::{Agents, calls, handle, tabbed};
use super::net::Net;
use super::pump::Pump;
use crate::tabs::{Bindings, Local, TabStart};

/// The sessions of the harness's server as the tabs reach them.
pub(super) struct Registry {
    pub(super) agents: Rc<Agents>,
    pub(super) net: Arc<Net>,
    pub(super) pump: Rc<Pump>,
    pub(super) tabs: Rc<Bindings>,
    /// The server's workspace of each folder, which a new agent tab opens its server tab in.
    pub(super) workspaces: RefCell<HashMap<PathBuf, String>>,
}

/// Whether `command` only reads, which what the app keeps of the session answers.
fn reads(command: &Command) -> bool {
    matches!(
        command,
        Command::State | Command::Offer | Command::Settings | Command::Thread | Command::Take(_) | Command::Subscribe
    )
}

impl Registry {
    /// The way to `session` and its number there now.
    fn link_to(&self, session: SessionId) -> (Arc<dyn Way>, u64) {
        let id = (self.agents.moved.borrow().get(&session).copied()).unwrap_or(session.get());
        (Arc::clone(&self.net) as Arc<dyn Way>, id)
    }

    /// Runs `work` on `session`'s lane; `then` hears what it found on the test's thread.
    pub(super) fn run<R: Send + 'static>(
        &self,
        session: SessionId,
        work: impl FnOnce(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
        then: impl FnOnce(Result<R, Unreached>) + 'static,
    ) {
        let (way, id) = self.link_to(session);
        let hop = self.pump.hop(then);
        let job: lane::Job = Box::new(move || {
            hop(work(&*way, id));
            Step::Done
        });
        if self.agents.lanes.run(session, job).is_err() {
            panic!("the session's lane takes the call");
        }
    }

    /// Sends `command` under `once` on `session`'s lane, asked after while the server still runs it (E424).
    fn send(&self, session: SessionId, command: Command, once: Option<String>, done: Then<Result<Reply, Unreached>>) {
        let (way, id) = self.link_to(session);
        let agents = Rc::clone(&self.agents);
        let hop = self.pump.hop(move |reply: Result<Reply, Unreached>| {
            if matches!(reply, Err(Unreached::Mismatch)) {
                agents.mirrors.with(session, |mirror| {
                    mirror.link = Link::Mismatch(ide_agent_host::reach::mismatch())
                });
            }
            done(reply);
        });
        let job: lane::Job = Box::new(move || {
            calls::asking(
                move || calls::command(&*way, id, &command, once.as_deref()),
                hop,
                calls::ASKS,
            )
        });
        if self.agents.lanes.run(session, job).is_err() {
            panic!("the session's lane takes the call");
        }
    }

    fn kept(&self, session: SessionId, command: &Command) -> Option<Result<Reply, Unreached>> {
        if !reads(command) {
            return None;
        }
        let answer = |mirror: &mut Mirror| match command {
            Command::State => mirror.flags().map(Reply::State),
            Command::Offer => Some(Reply::Offer(mirror.offer.clone())),
            Command::Settings => Some(Reply::Settings(mirror.settings.clone())),
            Command::Thread => (mirror.thread.as_ref()).map(|thread| Reply::Thread(Box::new((**thread).clone()))),
            Command::Take(subscriber) => Some(Reply::Batch(mirror.take(*subscriber))),
            Command::Subscribe => (mirror.claim()).map(|(subscriber, kind)| Reply::Subscribed {
                subscriber: Some(subscriber),
                kind,
            }),
            _ => None,
        };
        Some(
            self.agents
                .mirrors
                .with(session, answer)
                .flatten()
                .ok_or(Unreached::Gone),
        )
    }

    /// The link of `session`'s handle, on the session's lane.
    pub(super) fn server_handle(&self, session: SessionId) -> Option<(Option<PathKind>, handle::ServerHandle)> {
        let (kind, kept) = (self.agents.mirrors).with(session, |mirror| {
            (mirror.state.map(|state| state.kind), Arc::clone(&mirror.kept))
        })?;
        let (way, id) = self.link_to(session);
        let lane = self.agents.lanes.lane(session).ok()?;
        Some((
            kind,
            handle::ServerHandle {
                way,
                id,
                kept,
                lane,
                tabs: None,
            },
        ))
    }

    /// How an agent tab of thread `thread` in `folder` starts: as the server's tab it shows, as a new tab of the
    /// folder's workspace, or, where the server keeps no tabs, as before (`server_tabs::tab_start`).
    fn tab_start(&self, thread: Option<&str>, folder: &std::path::Path) -> Option<TabStart> {
        self.net.client().filter(|client| client.keeps_tabs())?;
        if let Some(id) = thread.and_then(|thread| self.tabs.tab_of(&Local::Agent(thread.to_owned()))) {
            return Some(TabStart::Kept(id));
        }
        let workspace = self.workspaces.borrow().get(folder).cloned()?;
        Some(TabStart::Open {
            workspace,
            agent: ide_session::agents::CLAUDE,
            title: None,
        })
    }
}

impl ide_agent_host::reach::Sessions for Registry {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        self.ask(session, command).ok()
    }

    fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        if let Some(kept) = self.kept(session, &command) {
            return kept;
        }
        self.ask_then(session, command, None, Box::new(drop));
        Err(Unreached::Unanswered)
    }

    fn ask_then(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: Then<Result<Reply, Unreached>>,
    ) {
        if let Some(kept) = self.kept(session, &command) {
            return done(kept);
        }
        if let Command::Unsubscribe(subscriber) = command {
            let there = (self.agents.mirrors)
                .with(session, |mirror| mirror.leave(subscriber))
                .flatten();
            if let Some(there) = there {
                self.run(session, move |way, id| calls::leave(way, id, there), drop);
            }
            return done(Ok(Reply::Done));
        }
        self.send(session, command, once, done);
    }

    fn subscribe_then(&self, session: SessionId, done: Then<Option<(SubscriberId, PathKind)>>) {
        let claimed = self.agents.mirrors.with(session, Mirror::claim);
        if let Some(Some(claimed)) = claimed {
            return done(Some(claimed));
        }
        let feed = format!("feed-{}", ThreadId::new());
        let agents = Rc::clone(&self.agents);
        let work = move |way: &dyn Way, id| calls::open(way, id, &feed);
        self.run(session, work, move |found| {
            let Ok((opened, kind, learned)) = found else {
                return done(None);
            };
            let mut fresh = Some((opened, learned));
            let added = agents.mirrors.with(session, |mirror| {
                fresh.take().map(|(opened, learned)| mirror.add_feed(opened, learned))
            });
            let subscriber = added.flatten().or_else(|| {
                let (opened, learned) = fresh?;
                let mut mirror = Mirror::prepared(opened, kind, learned);
                let claimed = mirror.claim().map(|(subscriber, _)| subscriber);
                agents.mirrors.insert(session, mirror);
                claimed
            });
            done(subscriber.map(|subscriber| (subscriber, kind)));
        });
    }

    fn with_local_driver(&self, _: SessionId, _: &mut dyn FnMut(&mut Driver)) -> bool {
        false
    }

    fn handle(&self, session: SessionId) -> Option<Handle> {
        let (kind, link) = self.server_handle(session)?;
        Some(Handle::remote(kind?, Arc::new(link)))
    }

    fn rest(&self, _: &std::path::Path, resume: &str) -> Option<ide_agent_host::reach::Sleeper> {
        self.agents.asleep.rest(None, resume)
    }

    fn end_resting(&self, sleeper: &ide_agent_host::reach::Sleeper) {
        if let Some(there) = self.agents.asleep.end(sleeper) {
            self.net.end(there, calls::COMMAND);
        }
    }

    fn outlives_app(&self, _: SessionId) -> bool {
        true
    }

    fn link(&self, session: SessionId) -> Link {
        self.agents.link_of(session)
    }

    fn runs_once(&self, _: SessionId) -> bool {
        self.net.runs_once()
    }

    fn start(&self, _: Launch) -> Result<SessionId, LaunchError> {
        Err(LaunchError::Start("the harness runs no session in the app".into()))
    }

    fn start_then(&self, launch: Launch, done: Then<Result<SessionId, LaunchError>>) {
        let (Some(portable), Some(client)) = (launch.portable(), self.net.client()) else {
            return done(Err(LaunchError::Start("no server".into())));
        };
        let known: HashSet<u64> = self.agents.known.borrow().iter().map(|session| session.get()).collect();
        let thread = launch.thread.as_ref().map(|thread| thread.id().to_string());
        let tab = self.tab_start(thread.as_deref(), &launch.folder);
        let local = thread.clone().map(Local::Agent);
        let opening = matches!(tab, Some(TabStart::Open { .. }));
        let key = (local.as_ref().filter(|_| opening))
            .and_then(|local| self.tabs.kept_mut().key_of(local))
            .unwrap_or_else(|| format!("start-{}", ThreadId::new()));
        let keys = (key, format!("feed-{}", ThreadId::new()));
        let tabs = Rc::clone(&self.tabs);
        let (agents, net) = (Rc::clone(&self.agents), Arc::clone(&self.net));
        let job: lane::Job = match tab {
            Some(tab) => {
                let then = self.pump.hop(move |(started, entry): tabbed::Tabbed| {
                    let refused = entry.is_none() && matches!(started.0, calls::Start::Refused(_));
                    if let Some(local) = local.filter(|_| opening && refused) {
                        tabs.kept_mut().keys.insert(local, format!("open-{}", ThreadId::new()));
                    }
                    if let (Some(thread), Some(entry)) = (thread, entry.as_ref()) {
                        tabs.bind(&entry.id, Local::Agent(thread), Some(&entry.title));
                    }
                    started_there(&agents, &net, started, done);
                });
                Box::new(move || tabbed::start(client, portable, tab, &known, keys, then))
            }
            None => {
                let then = self
                    .pump
                    .hop(move |started: Started| started_there(&agents, &net, started, done));
                Box::new(move || starts::start_there(client, portable, &known, keys, then))
            }
        };
        if lane::alone(job).is_err() {
            panic!("a lane starts the session");
        }
    }

    fn end(&self, session: SessionId) {
        let agents = &self.agents;
        agents.known.borrow_mut().insert(session);
        // A session the server no longer runs is not ended there: its number may name another session now (C16).
        let missing = agents.link_of(session) == Link::Missing;
        let (way, id) = self.link_to(session);
        agents.moved.borrow_mut().remove(&session);
        agents.mirrors.remove(session);
        if !missing {
            let job: lane::Job = Box::new(move || {
                way.end(id, calls::COMMAND);
                Step::Done
            });
            let _ = agents.lanes.run(session, job);
        }
        agents.lanes.close(session);
    }
}

/// Takes in what a start in the server found, as `Routed::started` does.
fn started_there(agents: &Agents, net: &Net, started: Started, done: Then<Result<SessionId, LaunchError>>) {
    match started {
        (calls::Start::There(there), Some(Ok((opened, kind, learned)))) => {
            net.wake(there);
            let session = SessionId::new(there);
            agents.known.borrow_mut().insert(session);
            agents.mirrors.insert(session, Mirror::prepared(opened, kind, learned));
            done(Ok(session));
        }
        (calls::Start::There(_), _) | (calls::Start::Unclear, _) => done(Err(starts::unclear_start())),
        (calls::Start::Refused(error), _) => done(Err(error)),
        (calls::Start::NotTaken | calls::Start::Mismatch, _) => {
            done(Err(LaunchError::Start("no server took the start".into())));
        }
    }
}
