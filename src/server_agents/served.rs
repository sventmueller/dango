//! A session another process runs as the tabs reach it, the app's server's or the factory's there (E291, E289): what
//! a tab reads comes from what the app keeps of the session, and what it changes goes over the session's lane, with
//! the answer handed back on the main thread (E430).

use std::rc::Rc;
use std::sync::Arc;

use ide_session::{Command, Handle, PathKind, Reply, SessionId, SubscriberId};
use ide_thread::ThreadId;
use ide_ui_agent::{Link, Then, Unreached};

use super::mirror::{self, Mirror};
use super::way::Way;
use super::{Agents, calls, handle, on_server, run, run_asking};
use crate::context::AppContext;
use crate::leitstand::Back;

/// The sessions of one registry in another process, as the app keeps them.
#[derive(Clone)]
pub(crate) struct Served {
    pub(super) back: Back,
    pub(super) agents: Rc<Agents>,
}

/// Whether `command` only reads, which what the app keeps of the session answers.
fn reads(command: &Command) -> bool {
    matches!(
        command,
        Command::State | Command::Offer | Command::Settings | Command::Thread | Command::Take(_) | Command::Subscribe
    )
}

impl Served {
    pub(crate) fn new(cx: &AppContext) -> Served {
        Served {
            back: cx.back(),
            agents: Rc::clone(cx.server_agents()),
        }
    }

    /// What the app keeps of `session` that answers `command` without asking across; `None` for a command that goes
    /// there.
    fn kept(&self, session: SessionId, command: &Command) -> Option<Result<Reply, Unreached>> {
        if matches!(command, Command::Own(ide_session::OwnCommand::Policy)) {
            return Some(self.policy(session));
        }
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
        let answered = self.agents.mirrors.with(session, answer).flatten();
        Some(answered.ok_or(Unreached::Gone))
    }

    /// The own agent's policy as the session last said it, asked for again off the main thread; the tabs refresh
    /// once it changed.
    fn policy(&self, session: SessionId) -> Result<Reply, Unreached> {
        let (kept, ask) = (self.agents.mirrors)
            .with(session, |mirror| {
                let ask = !std::mem::replace(&mut mirror.policy_asking, true);
                (mirror.policy.clone(), ask)
            })
            .ok_or(Unreached::Gone)?;
        if ask {
            let done = move |cx: &AppContext, reply: Result<Reply, Unreached>| {
                let changed = cx.server_agents().mirrors.with(session, |mirror| {
                    mirror.policy_asking = false;
                    let Ok(reply @ Reply::Policy(_)) = reply else {
                        return false;
                    };
                    let changed = format!("{:?}", mirror.policy) != format!("{:?}", Some(&reply));
                    mirror.policy = Some(reply);
                    changed
                });
                if changed == Some(true) {
                    ide_ui_agent::session_changed(cx.agent(), session);
                }
            };
            self.send_with(session, Command::Own(ide_session::OwnCommand::Policy), None, done);
        }
        Ok(kept.unwrap_or(Reply::Policy(None)))
    }

    /// Sends `command` to `session` on its lane, under `once` where the tab named it, asked after again while the
    /// other side still runs it; `done` hears the reply.
    fn send(&self, session: SessionId, command: Command, once: Option<String>, done: Then<Result<Reply, Unreached>>) {
        self.send_with(session, command, once, move |_, reply| done(reply));
    }

    /// As [`Served::send`], `done` getting the app's context with the reply.
    fn send_with(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: impl FnOnce(&AppContext, Result<Reply, Unreached>) + 'static,
    ) {
        let ask = move |way: &dyn Way, id| calls::command(way, id, &command, once.as_deref());
        if self.back.with(|cx| run_asking(cx, session, ask, done)).is_none() {
            ide_core::diag::report("server", "the app context is gone before a command went out");
        }
    }

    /// Lets the tab's feed `subscriber` of `session` go, here and there.
    fn leave(&self, session: SessionId, subscriber: SubscriberId) {
        let there = self
            .agents
            .mirrors
            .with(session, |mirror| mirror.leave(subscriber))
            .flatten();
        if let Some(there) = there {
            self.send(session, Command::Unsubscribe(there), None, Box::new(drop));
        }
    }

    /// As `Sessions::ask`: what the app keeps answers at once, the rest goes out without its answer, which then is
    /// unanswered.
    pub(crate) fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        if let Some(kept) = self.kept(session, &command) {
            return kept;
        }
        if let Command::Unsubscribe(subscriber) = command {
            self.leave(session, subscriber);
            return Ok(Reply::Done);
        }
        self.ask_then(session, command, None, Box::new(drop));
        Err(Unreached::Unanswered)
    }

    /// As `Sessions::ask_then`.
    pub(crate) fn ask_then(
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
            self.leave(session, subscriber);
            return done(Ok(Reply::Done));
        }
        if !matches!(command, Command::Own(_)) {
            return self.send(session, command, once, done);
        }
        let agents = Rc::clone(&self.agents);
        let keep = move |reply: Result<Reply, Unreached>| {
            if let Ok(policy @ Reply::Policy(_)) = &reply {
                agents
                    .mirrors
                    .with(session, |mirror| mirror.policy = Some(policy.clone()));
            }
            done(reply);
        };
        self.send(session, command, once, Box::new(keep));
    }

    /// The handle of `session`, which reaches across.
    pub(crate) fn handle(&self, session: SessionId) -> Option<Handle> {
        let (kind, link) = self.server_handle(session)?;
        Some(Handle::remote(kind?, Arc::new(link)))
    }

    /// The link of `session`'s handle, on the session's lane, with the kind of path it takes.
    pub(super) fn server_handle(
        &self,
        session: SessionId,
    ) -> Option<(Option<ide_session::PathKind>, handle::ServerHandle)> {
        let (kind, kept) = (self.agents.mirrors).with(session, |mirror| {
            (mirror.state.map(|state| state.kind), Arc::clone(&mirror.kept))
        })?;
        let (way, id) = self.back.with(|cx| self.agents.link(cx, session).ok()).flatten()?;
        let lane = self.agents.lanes.lane(session).ok()?;
        let tabs = Some((self.back.clone(), session));
        Some((
            kind,
            handle::ServerHandle {
                way,
                id,
                kept,
                lane,
                tabs,
            },
        ))
    }

    /// Asks again under its id each change of a session's handle whose outcome stayed unclear (E424).
    pub(super) fn ask_after_unclear(&self) {
        let reached = |session| self.agents.link_of(session).reaches();
        for session in self.agents.mirrors.sessions(reached) {
            if let Some((_, link)) = self.server_handle(session) {
                link.ask_after_unclear();
            }
        }
    }

    /// As `Sessions::subscribe_then`: the subscription made with the start, else a feed opened there for the tab off
    /// the main thread, with its snapshot (E430); the app keeps the session from then on.
    pub(crate) fn subscribe_then(&self, session: SessionId, done: Then<Option<(SubscriberId, PathKind)>>) {
        let claimed = self.agents.mirrors.with(session, Mirror::claim);
        if let Some(Some(claimed)) = claimed {
            return done(Some(claimed));
        }
        let known = claimed.is_some();
        let feed = format!("feed-{}", ThreadId::new());
        let work = move |way: &dyn Way, id| {
            let (opened, kind) = calls::open(way, id, &feed)?;
            let fresh = (!known).then(|| (calls::learn(way, id), calls::state(way, id).ok(), !way.keeps_ids()));
            Ok((opened, kind, fresh))
        };
        let opened = move |cx: &AppContext, found: Result<_, Unreached>| {
            let Ok((opened, kind, fresh)) = found else {
                return done(None);
            };
            let mirrors = &cx.server_agents().mirrors;
            let mut opened = Some(opened);
            let added = mirrors.with(session, |mirror| opened.take().map(|opened| mirror.add_feed(opened)));
            let subscriber = match (added.flatten(), opened, fresh) {
                (Some(subscriber), _, _) => Some(subscriber),
                (None, Some(opened), Some((learned, state, older))) => {
                    let mut mirror = mirror::Mirror::prepared(opened, kind, learned, state);
                    if older && on_server(session) {
                        mirror.link = Link::Older;
                    }
                    let claimed = mirror.claim().map(|(subscriber, _)| subscriber);
                    mirrors.insert(session, mirror);
                    claimed
                }
                _ => None,
            };
            done(subscriber.map(|subscriber| (subscriber, kind)));
            super::catch_up(cx, session);
        };
        if self.back.with(|cx| run(cx, session, work, opened)).is_none() {
            ide_core::diag::report("server", "the app context is gone before a feed opened");
        }
    }

    /// How the tabs reach `session`.
    pub(crate) fn link(&self, session: SessionId) -> Link {
        self.agents.link_of(session)
    }

    /// Whether the other side runs a command sent again under the same id at most once (E424).
    pub(crate) fn runs_once(&self, session: SessionId) -> bool {
        (self.back)
            .with(|cx| self.agents.link(cx, session).is_ok_and(|(way, _)| way.keeps_ids()))
            .unwrap_or(false)
    }

    /// Takes in the session a start there opened with `opened`, whose subscription the tab that started it claims.
    pub(crate) fn prepare(&self, session: SessionId, opened: mirror::Opened, kind: PathKind, learned: super::Learned) {
        let (learned, state) = learned;
        self.agents
            .mirrors
            .insert(session, Mirror::prepared(opened, kind, learned, state));
        let _ = self.back.with(|cx| super::catch_up(cx, session));
    }

    /// Runs `job` on `session`'s lane after the calls before it, as what the registry's owner hears of the session.
    pub(crate) fn on_lane(&self, session: SessionId, job: impl FnOnce() + Send + 'static) {
        let job: super::lane::Job = Box::new(move || {
            job();
            super::lane::Step::Done
        });
        if self.agents.lanes.run(session, job).is_err() {
            ide_core::diag::report("server", "a session's lane did not take a call");
        }
    }

    /// Lets `session` go here once the tabs let it go; `last` is the last call its lane makes, as ending it there.
    pub(crate) fn forget(&self, session: SessionId, last: Option<Box<dyn FnOnce() + Send>>) {
        self.agents.mirrors.remove(session);
        if let Some(last) = last {
            self.on_lane(session, last);
        }
        self.agents.lanes.close(session);
    }
}
