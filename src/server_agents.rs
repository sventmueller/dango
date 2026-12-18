//! The AI tabs' sessions in the server (E291, docs/phase-22.md): a session whose launch can cross starts there and
//! runs on when the app quits; the rest, and every session while no server answers, stays in the app's registry,
//! which the tab then shows (E434). A tab that comes back with a session the server still runs joins it instead of
//! starting the agent again. A remote workspace's session runs in the server on its machine where there is one
//! (`remote`).
//!
//! The main thread never waits for a server (E430, docs/phase-29.md): what a tab reads of a session comes from what
//! the app keeps of it (`mirror`), and every call runs on the session's lane, in the order the tab made it, with the
//! answer handed back on the main thread. A prompt carries the id the tab made before sending it, under which the
//! server runs it at most once (E424). After the connection came back, every session is joined again with a whole
//! snapshot (E425, E426).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_session::{Offer, SessionId, SessionState};
use ide_thread::Capabilities;
use ide_ui_agent::{Link, Unreached};
use ide_wire::{Call, SERVER_SESSIONS};
use objc2::MainThreadMarker;

use crate::context::AppContext;

mod calls;
#[cfg(test)]
mod fault;
mod handle;
mod health;
mod index;
mod lane;
mod mirror;
mod remote;
mod routed;
mod served;
mod tabbed;
mod way;

pub(crate) use health::watch as watch_health;
pub(crate) use mirror::Opened;
pub(crate) use remote::{connect as connect_host, host_client, with_host};
#[cfg(feature = "selftest")]
pub(crate) use routed::kept;
pub(crate) use served::Served;
pub(crate) use tabbed::{Answered, TerminalAsk, terminal as terminal_tab};
pub(crate) use way::Way;

/// The agent's offer and settings with the session's flags, as a worker read them.
pub(crate) type Learned = ((Option<Offer>, Option<Capabilities>), Option<SessionState>);

/// How long a call made for the server's own questions may take.
const ASK: Duration = Duration::from_secs(2);

/// What the app keeps of the sessions servers run for its tabs.
#[derive(Default)]
pub(crate) struct Agents {
    mirrors: mirror::Mirrors,
    lanes: lane::Lanes,
    /// The sessions the app's server runs by the agent's id of each.
    index: index::Index,
    /// The server's sessions this app run started, joined or ended; a start joins only one that outlived an earlier
    /// run, since another tab may follow the same agent session and an ended one may not have stopped yet.
    known: RefCell<HashSet<SessionId>>,
    /// The sessions in the app's registry because no server took them (E434).
    fallback: RefCell<HashSet<SessionId>>,
    /// The app's server's number of a session that changed it as the server started again (E426).
    moved: RefCell<HashMap<SessionId, u64>>,
    /// The servers of remote workspaces' machines and their sessions.
    hosts: remote::Hosts,
    health: health::Watch,
}

/// The sessions the AI tabs start, in the server where they can be.
pub(crate) fn tab_sessions(cx: &AppContext) -> Rc<dyn ide_ui_agent::Sessions> {
    Rc::new(routed::Routed {
        local: crate::leitstand::tab_sessions(cx.back()),
        served: Served::new(cx),
    })
}

/// Answers the server's question `id` with what this app's editor knows (E291), sending it off the main thread.
pub(crate) fn asked(cx: &AppContext, id: i64, ask: ide_wire::Ask) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let answer = match ask {
        ide_wire::Ask::Diagnostics { root, path } => {
            serde_json::to_string(&ide_ui_lsp::agent_diagnostics(&root).diagnostics(path.as_deref())).ok()
        }
    };
    crate::server_link::off_main(move || {
        let _ = client.call(Call::Answer { id, answer }, ASK);
    });
}

/// Reads what the server's session `id` published, once the server said there is something.
pub(crate) fn fed(cx: &AppContext, id: u64) {
    let session = cx.server_agents().app_id(id);
    read(cx, session, Vec::new());
}

/// Reads `session` once after the app took it in: the server tells of news only while a feed is empty, so news that
/// came before the app kept the session would never be told again.
fn catch_up(cx: &AppContext, session: SessionId) {
    read(cx, session, Vec::new());
}

/// A new feed of session `id` there under `key`, with its first batch, and the path the session takes.
pub(crate) fn open(way: &dyn Way, id: u64, key: &str) -> Result<(Opened, ide_session::PathKind), Unreached> {
    calls::open(way, id, key)
}

/// What the agent of session `id` there offers, with the session's flags.
pub(crate) fn learn(way: &dyn Way, id: u64) -> Learned {
    (calls::learn(way, id), calls::state(way, id).ok())
}

/// Reads what `session`, one of the factory's there, published, once its registry said there is something (E430).
pub(crate) fn factory_fed(cx: &AppContext, session: SessionId) {
    read(cx, session, Vec::new());
}

/// The app found its server again: every session the tabs follow there is joined again (E426).
pub(crate) fn connected(cx: &AppContext) {
    let agents = cx.server_agents();
    agents.index.reset();
    for session in agents.mirrors.sessions(of_own_server) {
        rejoin(cx, session);
    }
}

/// The connection to the app's server ended: the tabs on its sessions show that the app connects again.
pub(crate) fn disconnected(cx: &AppContext) {
    cx.server_agents().index.reset();
    relink(cx, |_| Link::Reconnecting);
}

/// The app found no server to talk to: the tabs on its sessions show that, or that it speaks another protocol (E434).
pub(crate) fn unreachable(cx: &AppContext, mismatch: Option<Explained>) {
    relink(cx, |link| match (&mismatch, link) {
        (_, Link::Missing) => Link::Missing,
        (Some(why), _) => Link::Mismatch(why.clone()),
        (None, _) => Link::Lost,
    });
}

/// Sets how the tabs reach each session of the app's server to what `to` makes of it.
fn relink(cx: &AppContext, to: impl Fn(&Link) -> Link) {
    let agents = cx.server_agents();
    for session in agents.mirrors.sessions(of_own_server) {
        agents.mirrors.with(session, |mirror| mirror.link = to(&mirror.link));
        ide_ui_agent::session_link_changed(cx.agent(), session);
    }
}

/// Whether tabs wait for the app's server to answer again.
fn waits_for_server(cx: &AppContext) -> bool {
    let agents = cx.server_agents();
    let waiting = |session: SessionId| {
        agents
            .mirrors
            .with(session, |mirror| matches!(mirror.link, Link::Lost | Link::Reconnecting))
            .unwrap_or(false)
    };
    !agents
        .mirrors
        .sessions(|session| of_own_server(session) && waiting(session))
        .is_empty()
}

/// Whether `session` is one of the servers' agent sessions rather than the app's own.
fn on_server(session: SessionId) -> bool {
    session.get() > SERVER_SESSIONS
}

/// Whether `session` runs in the app's own server: one of its agent sessions or of its factory's (E289).
fn of_own_server(session: SessionId) -> bool {
    let factory = crate::leitstand::remote::is_factory(session) && !crate::leitstand::remote::is_host_factory(session);
    (on_server(session) && !remote::is_remote(session)) || factory
}

impl Agents {
    /// The app's id of the session the app's server numbers `id`.
    fn app_id(&self, id: u64) -> SessionId {
        (self.moved.borrow().iter())
            .find(|(_, there)| **there == id)
            .map_or_else(|| SessionId::new(id), |(session, _)| *session)
    }

    /// The way to the process that runs `session` and its number there.
    fn link(&self, cx: &AppContext, session: SessionId) -> Result<(Arc<dyn Way>, u64), Unreached> {
        if remote::is_remote(session) {
            let (client, id) = self.hosts.link(session)?;
            return Ok((client, id));
        }
        if crate::leitstand::remote::is_factory(session) {
            return crate::leitstand::remote::factory_way(cx, session).ok_or(Unreached::Unreachable);
        }
        let client = cx.server().client().ok_or(Unreached::Unreachable)?;
        let id = self.moved.borrow().get(&session).copied().unwrap_or(session.get());
        Ok((client, id))
    }

    /// How the tabs reach `session`.
    fn link_of(&self, session: SessionId) -> Link {
        if !on_server(session) {
            return match self.fallback.borrow().contains(&session) {
                true => Link::Fallback,
                false => Link::Here,
            };
        }
        self.mirrors
            .with(session, |mirror| mirror.link.clone())
            .unwrap_or(Link::Missing)
    }

    /// The session's server numbers it `there` now.
    fn moved_to(&self, session: SessionId, there: u64) {
        if remote::is_remote(session) {
            return self.hosts.moved(session, there);
        }
        let mut moved = self.moved.borrow_mut();
        if there == session.get() {
            moved.remove(&session);
        } else {
            moved.insert(session, there);
        }
    }
}

/// `then` on the main thread, for a worker to call with what it found; dropped unrun where nothing runs the main
/// thread, as in a unit test.
pub(crate) fn on_main<T: Send + 'static>(then: impl FnOnce(T) + 'static) -> Box<dyn FnOnce(T) + Send> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Box::new(drop);
    };
    let then: Box<dyn FnOnce(T)> = Box::new(then);
    let bound = MainThreadBound::new(then, mtm);
    Box::new(move |value| {
        ide_core::main_thread::main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let then = bound.into_inner(mtm);
                ide_core::main_thread::guarded((), || then(value));
            }
        });
    })
}

type After<R> = Box<dyn FnOnce(&AppContext, Result<R, Unreached>)>;

/// Runs `work` with the way to `session`'s other process on the session's lane, after the calls before it; `then` gets
/// what it found on the main thread, or at once why it did not run. A message one side could not read shows in the
/// tabs.
fn run<R: Send + 'static>(
    cx: &AppContext,
    session: SessionId,
    work: impl FnOnce(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
    then: impl FnOnce(&AppContext, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| {
        hop(work(&*way, id));
        lane::Step::Done
    };
    run_job(cx, session, job, then);
}

/// As [`run`] for `ask`, which is asked again a pause apart while it does not settle, at most [`calls::ASKS`] times,
/// the calls after it waiting (E424).
fn run_asking<R: Send + 'static>(
    cx: &AppContext,
    session: SessionId,
    mut ask: impl FnMut(&dyn Way, u64) -> Option<Result<R, Unreached>> + Send + 'static,
    then: impl FnOnce(&AppContext, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| calls::asking(move || ask(&*way, id), hop, calls::ASKS);
    run_job(cx, session, job, then);
}

/// What hands a worker's result back to the main thread.
type Hop<R> = Box<dyn FnOnce(Result<R, Unreached>) + Send>;

fn run_job<R: Send + 'static>(
    cx: &AppContext,
    session: SessionId,
    job: impl FnOnce(Arc<dyn Way>, u64, Hop<R>) -> lane::Step + Send + 'static,
    then: impl FnOnce(&AppContext, Result<R, Unreached>) + 'static,
) {
    let agents = cx.server_agents();
    let then: Rc<RefCell<Option<After<R>>>> = Rc::new(RefCell::new(Some(Box::new(then))));
    let finish = {
        let then = Rc::clone(&then);
        move |cx: &AppContext, result: Result<R, Unreached>| {
            if matches!(result, Err(Unreached::Mismatch)) {
                misunderstood(cx, session);
            }
            if let Some(then) = then.borrow_mut().take() {
                then(cx, result);
            }
        }
    };
    let (way, id) = match agents.link(cx, session) {
        Ok(link) => link,
        Err(why) => return finish(cx, Err(why)),
    };
    let hop: Hop<R> = {
        let (back, finish) = (cx.back(), finish.clone());
        on_main(move |result| {
            back.with(|cx| finish(cx, result));
        })
    };
    if agents.lanes.run(session, Box::new(move || job(way, id, hop))).is_err() {
        finish(cx, Err(Unreached::Unreachable));
    }
}

/// The server could not read the app's message about `session`, or the app the server's: the tabs show it (E434).
fn misunderstood(cx: &AppContext, session: SessionId) {
    let why = ide_ui_agent::mismatch();
    let changed = (cx.server_agents().mirrors)
        .with(session, |mirror| mirror.link = Link::Mismatch(why))
        .is_some();
    if changed {
        ide_ui_agent::session_link_changed(cx.agent(), session);
    }
}

/// Reads what `session`'s feeds hold, the whole thread for those in `whole` (E427); news while it runs reads once
/// more after it, so a burst of news costs one read at a time (E430).
fn read(cx: &AppContext, session: SessionId, whole: Vec<ide_session::SubscriberId>) {
    let agents = cx.server_agents();
    if !agents
        .mirrors
        .with(session, |mirror| mirror.begin_read())
        .unwrap_or(false)
    {
        return;
    }
    let feeds = agents
        .mirrors
        .with(session, |mirror| mirror.feeds())
        .unwrap_or_default();
    let resynced = !whole.is_empty();
    let work = move |way: &dyn Way, id| Ok(calls::read(way, id, &feeds, &whole));
    run(cx, session, work, move |cx, found| {
        let next = (cx.server_agents().mirrors).with(session, |mirror| mirror.end_read(found.unwrap_or_default()));
        ide_ui_agent::session_fed(cx.agent(), session);
        if resynced || next.as_ref().is_some_and(|next| next.lost) {
            ide_ui_agent::session_resynced(cx.agent(), session);
        }
        match next {
            Some(next) if next.unknown => rejoin(cx, session),
            Some(next) if next.again || !next.gaps.is_empty() => read(cx, session, next.gaps),
            _ => {}
        }
    });
}

/// Joins `session` again on its server's new connection: each feed subscribed again with a whole snapshot in place of
/// what the tab had, or the session shown as missing there (E425, E426).
fn rejoin(cx: &AppContext, session: SessionId) {
    let agents = cx.server_agents();
    let Some((resume, keys, left)) = agents.mirrors.with(session, |mirror| {
        mirror.link = Link::Reconnecting;
        let left: Vec<_> = mirror.feeds().into_iter().map(|(_, there)| there).collect();
        (mirror.resume(), mirror.keys(), left)
    }) else {
        return;
    };
    ide_ui_agent::session_link_changed(cx.agent(), session);
    let work = move |way: &dyn Way, id| {
        let older = !way.keeps_ids() && on_server(session);
        calls::rejoin(way, id, resume.as_deref(), &keys, &left).map(|(id, rejoined)| (id, rejoined, older))
    };
    run(cx, session, work, move |cx, found| {
        let agents = cx.server_agents();
        match found {
            Ok((there, rejoined, older)) => {
                agents.moved_to(session, there);
                agents.mirrors.with(session, |mirror| mirror.rejoined(rejoined, older));
                catch_up(cx, session);
            }
            Err(Unreached::Gone) => {
                agents.mirrors.with(session, mirror::Mirror::missing);
            }
            Err(Unreached::Mismatch) => {}
            Err(_) => {
                agents.mirrors.with(session, |mirror| mirror.link = Link::Lost);
            }
        }
        ide_ui_agent::session_link_changed(cx.agent(), session);
        ide_ui_agent::session_fed(cx.agent(), session);
    });
}

/// Runs `then` once the app knows the sessions its server runs, read once per connection off the main thread (E430).
fn ready(cx: &AppContext, then: Box<dyn FnOnce()>) {
    let Some(client) = cx.server().client() else {
        return then();
    };
    if !cx.server_agents().index.when_read(then) {
        return;
    }
    let back = cx.back();
    let read = on_main(move |sessions| {
        back.with(|cx| cx.server_agents().index.read(sessions));
    });
    crate::server_link::off_main(move || read(index::list(&client)));
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ide_server::Client;

    /// A served hub without sessions and a client of it; the folder must outlive both.
    pub(crate) fn served(name: &str) -> (ide_core::testing::Scratch, Arc<ide_server::Hub>, Arc<Client>) {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
        (dir, hub, Arc::new(client))
    }

    #[test]
    fn only_the_servers_numbers_are_its_sessions() {
        assert!(!on_server(SessionId::new(1)));
        assert!(!on_server(SessionId::new(SERVER_SESSIONS)));
        assert!(on_server(SessionId::new(SERVER_SESSIONS + 1)));
    }

    #[test]
    fn a_session_a_restarted_server_numbers_anew_keeps_the_apps_id() {
        let agents = Agents::default();
        let session = SessionId::new(SERVER_SESSIONS + 4);
        assert_eq!(agents.app_id(SERVER_SESSIONS + 4), session);
        agents.moved_to(session, SERVER_SESSIONS + 9);
        assert_eq!(
            agents.app_id(SERVER_SESSIONS + 9),
            session,
            "its news reach the same tab"
        );
        agents.moved_to(session, SERVER_SESSIONS + 4);
        assert!(agents.moved.borrow().is_empty());
    }

    #[test]
    fn a_session_no_server_took_shows_so_and_one_the_app_lost_shows_missing() {
        let agents = Agents::default();
        let here = SessionId::new(3);
        assert_eq!(agents.link_of(here), Link::Here);
        agents.fallback.borrow_mut().insert(here);
        assert_eq!(agents.link_of(here), Link::Fallback);
        assert_eq!(agents.link_of(SessionId::new(SERVER_SESSIONS + 1)), Link::Missing);
    }
}
