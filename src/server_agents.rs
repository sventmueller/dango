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
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_companion::wire::WindowEvent;
use ide_core::explain::Explained;
use ide_session::{Offer, SessionId, SessionState};
use ide_thread::Capabilities;
use ide_ui_agent::{Link, Unreached};
use ide_wire::SERVER_SESSIONS;
use objc2::MainThreadMarker;

use crate::context::AppContext;
use lane::Step;
use rejoins::{Follows, Went};

mod apart;
mod asleep;
mod calls;
#[cfg(test)]
mod fault;
mod handle;
mod health;
mod index;
mod lane;
mod mirror;
mod reads;
mod rejoins;
mod remote;
mod routed;
mod served;
mod tabbed;
mod way;

pub(crate) use apart::{Joined, terminal as terminal_apart};
#[cfg(feature = "selftest")]
pub(crate) use asleep::rest_on_the_only_session;
pub(crate) use health::{Backoff, follow as follow_health, watch as watch_health};
#[cfg(test)]
pub(crate) use remote::connected_in_test;
pub(crate) use remote::{connect as connect_host, connect_pinned as connect_host_pinned, host_client, with_host};
#[cfg(feature = "selftest")]
pub(crate) use routed::kept;
pub(crate) use served::Served;
pub(crate) use tabbed::{Answered, TerminalAsk, terminal as terminal_tab};
pub(crate) use way::Way;

/// The agent's offer and settings with the session's flags, as a worker read them.
pub(crate) type Learned = ((Option<Offer>, Option<Capabilities>), SessionState);

/// A feed opened on a session there, the path the session takes, what its agent offers and its flags.
pub(crate) type Opening = (mirror::Opened, ide_session::PathKind, Learned);

/// How long a call made for the server's own questions may take.
const ASK: Duration = Duration::from_secs(2);

/// What the app keeps of the sessions servers run for its tabs.
#[derive(Default)]
pub(crate) struct Agents {
    mirrors: mirror::Mirrors,
    lanes: lane::Lanes,
    /// The sessions the app's server runs by the agent's id of each.
    index: index::Index,
    /// The sessions tabs rest on while they sleep in their server (E453).
    asleep: asleep::Asleep,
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

/// Answers the server's `question` with what this app's editor knows (E291), sending it off the main thread.
pub(crate) fn asked(cx: &AppContext, question: ide_server::Question) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let answer = match question.call.read() {
        Ok(WindowEvent::Diagnostics { root, path }) => {
            ide_wire::Content::of(&ide_ui_lsp::agent_diagnostics(&root).diagnostics(path.as_deref())).ok()
        }
        _ => None,
    };
    crate::server_link::off_main(move || {
        client.answer(&question, answer);
    });
}

/// Reads what the server's session `id` published, once the server said there is something.
pub(crate) fn fed(cx: &AppContext, id: u64) {
    asleep::fed(cx, &None, id);
    let session = cx.server_agents().app_id(id);
    read(cx, session);
}

/// The server of the machine whose stand-ins are in `bin`, or the app's, listed its sessions as `entries` beside its
/// tabs.
pub(crate) fn listed(cx: &AppContext, bin: Option<&Path>, entries: &[ide_wire::SessionEntry]) {
    (cx.server_agents().asleep).listed(&bin.map(Path::to_path_buf), entries);
}

/// Whether session `there` of that server was asleep when it listed its sessions last (E453).
pub(crate) fn sleeps(cx: &AppContext, bin: Option<&Path>, there: u64) -> bool {
    (cx.server_agents().asleep).sleeps(&bin.map(Path::to_path_buf), there)
}

/// Reads `session` once after the app took it in: the server tells of news only while a feed is empty, so news that
/// came before the app kept the session would never be told again.
fn catch_up(cx: &AppContext, session: SessionId) {
    read(cx, session);
}

/// Opens a feed of session `id` there under a new key, as a step of the lane that runs it; `done` hears its first batch.
pub(crate) fn open(way: Arc<dyn Way>, id: u64, done: impl FnOnce(Result<Opening, Unreached>) + Send + 'static) -> Step {
    let key = format!("feed-{}", ide_thread::ThreadId::new());
    let open = move |way: &dyn Way| calls::open(way, id, &key);
    calls::opening(way, open, move |opened| {
        done(opened);
        Step::Done
    })
}

/// Reads what `session`, one of the factory's there, published, once its registry said there is something (E430).
pub(crate) fn factory_fed(cx: &AppContext, session: SessionId) {
    read(cx, session);
}

/// The app found its server again: every session the tabs follow there is joined again (E426).
pub(crate) fn connected(cx: &AppContext) {
    let agents = cx.server_agents();
    agents.index.reset();
    rejoin_all(cx, agents.mirrors.sessions(of_own_server));
    asleep::connected(cx, None);
}

/// Whether one of the sessions `of` says is still to be joined on its connection.
pub(crate) fn joining(cx: &AppContext, of: impl Fn(SessionId) -> bool) -> bool {
    let mirrors = &cx.server_agents().mirrors;
    let open = |session: SessionId| mirrors.with(session, |mirror| mirror.rejoins.is_open()) == Some(true);
    mirrors.sessions(of).into_iter().any(open)
}

/// [`joining`] for the sessions of the app's own server.
pub(crate) fn joining_own(cx: &AppContext) -> bool {
    joining(cx, of_own_server)
}

/// The connection to the app's server ended: the tabs on its sessions show that the app connects again.
pub(crate) fn disconnected(cx: &AppContext) {
    cx.server_agents().index.reset();
    cx.server_agents().asleep.forget(&None);
    relink(cx, of_own_server, |_| Link::Reconnecting);
}

/// The connection to the machine's server that runs the order sessions `of` says ended: their tabs show that the app
/// connects again, or that it found no server, for `failed` where that is of another version.
pub(crate) fn factory_disconnected(cx: &AppContext, of: impl Fn(SessionId) -> bool, failed: Option<Option<Explained>>) {
    let link = match failed {
        None => Link::Reconnecting,
        Some(None) => Link::Lost,
        Some(Some(why)) => Link::Mismatch(why),
    };
    relink(cx, of, |before| match before {
        Link::Missing => Link::Missing,
        _ => link.clone(),
    });
}

/// The machine's server that runs the order sessions `of` says answers on a new connection, on which they are joined
/// again.
pub(crate) fn factory_connected(cx: &AppContext, of: impl Fn(SessionId) -> bool) {
    rejoin_all(cx, cx.server_agents().mirrors.sessions(of));
}

/// Whether tabs follow one of the sessions `of` says.
pub(crate) fn follows(cx: &AppContext, of: impl Fn(SessionId) -> bool) -> bool {
    !cx.server_agents().mirrors.sessions(of).is_empty()
}

/// The app found no server to talk to: the tabs on its sessions show that, or that it speaks another protocol (E434).
pub(crate) fn unreachable(cx: &AppContext, mismatch: Option<Explained>) {
    relink(cx, of_own_server, |link| match (&mismatch, link) {
        (_, Link::Missing) => Link::Missing,
        (Some(why), _) => Link::Mismatch(why.clone()),
        (None, _) => Link::Lost,
    });
}

/// Sets how the tabs reach each session `of` says to what `to` makes of it.
fn relink(cx: &AppContext, of: impl Fn(SessionId) -> bool, to: impl Fn(&Link) -> Link) {
    let agents = cx.server_agents();
    for session in agents.mirrors.sessions(of) {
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
        let kept = self.mirrors.with(session, |mirror| mirror.link.clone());
        if !on_server(session) {
            // The app keeps nothing of a factory's session before its first feed opened.
            if let Some(link) = kept {
                return link;
            }
            return match self.fallback.borrow().contains(&session) {
                true => Link::Fallback,
                false => Link::Here,
            };
        }
        kept.unwrap_or(Link::Missing)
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
        Step::Done
    };
    run_job(cx, session, job, then);
}

/// As [`run`] for `open`, which opens a feed and goes again while the server has no room for the thread now (E473).
fn run_opening<R: Send + 'static>(
    cx: &AppContext,
    session: SessionId,
    mut open: impl FnMut(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
    then: impl FnOnce(&AppContext, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| {
        calls::opening(
            way,
            move |way| open(way, id),
            move |opened| {
                hop(opened);
                Step::Done
            },
        )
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
    job: impl FnOnce(Arc<dyn Way>, u64, Hop<R>) -> Step + Send + 'static,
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

/// Reads what `session`'s feeds hold, the whole thread for those that missed a batch (E427); news while it runs reads
/// once more after it, so a burst of news costs one read at a time (E430). One that failed goes again after a pause,
/// and after an answer the app cannot read the tabs show that, until the session is joined again (E471).
fn read(cx: &AppContext, session: SessionId) {
    let mirrors = &cx.server_agents().mirrors;
    let Some(feeds) = mirrors.with(session, mirror::Mirror::begin_read).flatten() else {
        return;
    };
    let resynced = feeds.iter().any(|feed| feed.whole);
    let front = front(cx, session);
    let work = move |way: &dyn Way, id| {
        let _turn = if resynced { way.turn(&front) } else { None };
        calls::read(way, id, &feeds)
    };
    run(cx, session, work, move |cx, found| {
        let agents = cx.server_agents();
        let connected = agents.link(cx, session).is_ok();
        let next = agents.mirrors.with(session, |mirror| mirror.end_read(found, connected));
        ide_ui_agent::session_fed(cx.agent(), session);
        if resynced || next.as_ref().is_some_and(|next| next.lost) {
            ide_ui_agent::session_resynced(cx.agent(), session);
        }
        match next {
            Some(next) if next.unknown => rejoin(cx, session),
            Some(next) => match next.follows {
                Follows::Now => read(cx, session),
                Follows::Later(pause, round) => read_later(cx, session, pause, round),
                Follows::Nothing => {}
            },
            None => {}
        }
    });
}

/// Reads `session` again after `pause` unless the read after round `round` was overtaken meanwhile (E471).
fn read_later(cx: &AppContext, session: SessionId, pause: Duration, round: u64) {
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            let due = (cx.server_agents().mirrors).with(session, |mirror| mirror.read_due(round));
            if due == Some(true) {
                read(cx, session);
            }
        });
    });
}

/// The user wants `session`, whose server and the app did not understand each other, read again (E471): it is joined
/// again, or the app's server looked for again where no connection is open, which joins it.
fn read_again(cx: &AppContext, session: SessionId) {
    if cx.server_agents().link(cx, session).is_ok() {
        (cx.server_agents().mirrors).with(session, |mirror| mirror.rejoins.afresh());
        rejoin(cx, session);
    } else if of_own_server(session) {
        crate::server_link::retry(cx);
    }
}

/// Joins `sessions` again as their server's connection is new, those on screen first, as each whole thread takes its
/// turn on the connection (E471).
fn rejoin_all(cx: &AppContext, mut sessions: Vec<SessionId>) {
    sessions.sort_by_key(|session| !ide_ui_agent::session_shown(cx.agent(), *session));
    for session in sessions {
        rejoin(cx, session);
    }
}

/// Tabs came to the front: the threads of their sessions go before others from now on.
pub(crate) fn came_to_front(cx: &AppContext) {
    for session in cx.server_agents().mirrors.sessions(|_| true) {
        let _ = front(cx, session);
    }
}

/// Whether `session` is on screen, as it is now and as [`came_to_front`] says later.
fn front(cx: &AppContext, session: SessionId) -> ide_server::Front {
    let shown = ide_ui_agent::session_shown(cx.agent(), session);
    let front = (cx.server_agents().mirrors).with(session, |mirror| Arc::clone(&mirror.front));
    let front = front.unwrap_or_default();
    front.store(shown, std::sync::atomic::Ordering::Relaxed);
    front
}

/// Joins `session` again on its server's connection: each feed subscribed again with a whole snapshot in place of what
/// the tab had, or the session shown as missing there (E425, E426); one that sleeps there while no tab needs it stays
/// asleep (E453). A rejoin that failed goes again while the connection holds (E456).
fn rejoin(cx: &AppContext, session: SessionId) {
    let agents = cx.server_agents();
    let Some(before) = agents.mirrors.with(session, mirror::Mirror::begin_rejoin).flatten() else {
        return;
    };
    ide_ui_agent::session_link_changed(cx.agent(), session);
    let rest = may_rest(cx, session);
    let _ = front(cx, session);
    let expected = (agents.link(cx, session).ok()).and_then(|(way, _)| way.expect_turn(&before.front));
    let work = move |way: &dyn Way, id| {
        let _expected = expected;
        calls::join_again(way, id, &before, rest)
    };
    run(cx, session, work, move |cx, found| {
        let agents = cx.server_agents();
        let connected = agents.link(cx, session).is_ok();
        let after = match found {
            Ok(calls::Joined::Asleep(there, resume)) if may_rest(cx, session) => {
                return asleep::fell_asleep(cx, session, there, resume);
            }
            // A tab came to the front or got a prompt while the server was asked.
            Ok(calls::Joined::Asleep(..)) => agents.mirrors.with(session, |mirror| {
                mirror.rejoins.end(Went::Joined);
                Follows::Now
            }),
            Ok(calls::Joined::Again(there, rejoined)) => {
                agents.moved_to(session, there);
                let after = agents.mirrors.with(session, |mirror| {
                    mirror.rejoined(*rejoined);
                    mirror.rejoins.end(Went::Joined)
                });
                catch_up(cx, session);
                after
            }
            Err(why) => agents
                .mirrors
                .with(session, |mirror| mirror.not_rejoined(why, connected)),
        };
        ide_ui_agent::session_link_changed(cx.agent(), session);
        ide_ui_agent::session_fed(cx.agent(), session);
        match after {
            Some(Follows::Now) => rejoin(cx, session),
            Some(Follows::Later(pause, round)) => rejoin_later(cx, session, pause, round),
            Some(Follows::Nothing) | None => {}
        }
    });
}

/// Joins `session` again after `pause` unless its tabs let it go, another rejoin took the place of the one after round
/// `round`, or the connection itself went, whose reconnect joins it (E456).
fn rejoin_later(cx: &AppContext, session: SessionId, pause: Duration, round: u64) {
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            let agents = cx.server_agents();
            let due = agents.mirrors.with(session, |mirror| mirror.rejoin_due(round));
            if due == Some(true) && agents.link(cx, session).is_ok() {
                rejoin(cx, session);
            }
        });
    });
}

/// Whether nothing here needs `session` now, so one asleep in its server is left so (E453).
fn may_rest(cx: &AppContext, session: SessionId) -> bool {
    let unclear = (cx.server_agents().mirrors).with(session, |mirror| mirror.holds_unclear());
    on_server(session) && unclear == Some(false) && !ide_ui_agent::session_needed(cx.agent(), session)
}

/// The connected server told that the list of its sessions is at `revision`.
pub(crate) fn sessions_changed(cx: &AppContext, revision: u64) {
    cx.server_agents().index.heard(revision);
}

/// Runs `then` once the app knows the sessions its server runs, read off the main thread (E430).
fn ready(cx: &AppContext, then: Box<dyn FnOnce()>) {
    let Some(client) = cx.server().client() else {
        return then();
    };
    if !cx.server_agents().index.when_read(then) {
        return;
    }
    let back = cx.back();
    let read = on_main(move |list: Option<ide_wire::SessionList>| {
        back.with(|cx| {
            if let Some(list) = &list {
                cx.server_agents().asleep.listed(&None, &list.sessions);
            }
            cx.server_agents().index.read(list);
        });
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
    fn an_orders_session_shows_how_its_server_is_reached_and_goes_with_its_last_feed() {
        let agents = Agents::default();
        let session = SessionId::new(ide_wire::FACTORY_SESSIONS + 7);
        assert_eq!(agents.link_of(session), Link::Here);
        let lost = || {
            let mut mirror = mirror::Mirror::default();
            mirror.link = Link::Lost;
            mirror
        };
        agents.mirrors.insert(session, lost());
        assert_eq!(agents.link_of(session), Link::Lost);
        let own = SessionId::new(SERVER_SESSIONS + 7);
        agents.mirrors.insert(own, lost());
        agents.release_unfollowed();
        assert!(
            agents.mirrors.sessions(|_| true) == [own],
            "a tab owns the server's, which ends it"
        );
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
