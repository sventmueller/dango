//! How the app keeps up with the sessions its tabs follow in servers: it reads what they publish, and joins them again
//! once their connection is new (E425, E426, E471).

use std::sync::Arc;
use std::time::Duration;

use ide_session::SessionId;

use super::agents::{of_own_server, on_server};
use super::crossing::run;
use super::mirror::Mirror;
use super::rejoins::{Follows, Went};
use super::{calls, resting};
use crate::{Host, Way};

/// Reads what the server's session `id` published, once the server said there is something.
pub fn fed(cx: &dyn Host, id: u64) {
    resting::fed(cx, &None, id);
    let session = cx.server_agents().app_id(id);
    read(cx, session);
}

/// Reads `session` once after the app took it in: the server tells of news only while a feed is empty, so news that
/// came before the app kept the session would never be told again.
pub(super) fn catch_up(cx: &dyn Host, session: SessionId) {
    read(cx, session);
}

/// Reads what `session`, one of the factory's there, published, once its registry said there is something (E430).
pub fn factory_fed(cx: &dyn Host, session: SessionId) {
    read(cx, session);
}

/// Reads what `session`'s feeds hold, the whole thread for those that missed a batch (E427); news while it runs reads
/// once more after it, so a burst of news costs one read at a time (E430). One that failed goes again after a pause,
/// and after an answer the app cannot read the tabs show that, until the session is joined again (E471).
pub(super) fn read(cx: &dyn Host, session: SessionId) {
    let mirrors = &cx.server_agents().mirrors;
    let Some(feeds) = mirrors.with(session, Mirror::begin_read).flatten() else {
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
        cx.session_fed(session);
        if resynced || next.as_ref().is_some_and(|next| next.lost) {
            cx.session_resynced(session);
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
fn read_later(cx: &dyn Host, session: SessionId, pause: Duration, round: u64) {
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
pub(super) fn read_again(cx: &dyn Host, session: SessionId) {
    if cx.server_agents().link(cx, session).is_ok() {
        (cx.server_agents().mirrors).with(session, |mirror| mirror.rejoins.afresh());
        rejoin(cx, session);
    } else if of_own_server(session) {
        cx.look_for_server();
    }
}

/// Joins `sessions` again as their server's connection is new, those on screen first, as each whole thread takes its
/// turn on the connection (E471).
pub(super) fn rejoin_all(cx: &dyn Host, mut sessions: Vec<SessionId>) {
    sessions.sort_by_key(|session| !cx.session_shown(*session));
    for session in sessions {
        rejoin(cx, session);
    }
}

/// Tabs came to the front: the threads of their sessions go before others from now on.
pub fn came_to_front(cx: &dyn Host) {
    for session in cx.server_agents().mirrors.sessions(|_| true) {
        let _ = front(cx, session);
    }
}

/// Whether `session` is on screen, as it is now and as [`came_to_front`] says later.
fn front(cx: &dyn Host, session: SessionId) -> ide_server_client::Front {
    let shown = cx.session_shown(session);
    let front = (cx.server_agents().mirrors).with(session, |mirror| Arc::clone(&mirror.front));
    let front = front.unwrap_or_default();
    front.store(shown, std::sync::atomic::Ordering::Relaxed);
    front
}

/// Joins `session` again on its server's connection: each feed subscribed again with a whole snapshot in place of what
/// the tab had, or the session shown as missing there (E425, E426); one that sleeps there while no tab needs it stays
/// asleep (E453). A rejoin that failed goes again while the connection holds (E456).
fn rejoin(cx: &dyn Host, session: SessionId) {
    let agents = cx.server_agents();
    let Some(before) = agents.mirrors.with(session, Mirror::begin_rejoin).flatten() else {
        return;
    };
    cx.session_link_changed(session);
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
                return resting::fell_asleep(cx, session, there, resume);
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
        cx.session_link_changed(session);
        cx.session_fed(session);
        match after {
            Some(Follows::Now) => rejoin(cx, session),
            Some(Follows::Later(pause, round)) => rejoin_later(cx, session, pause, round),
            Some(Follows::Nothing) | None => {}
        }
    });
}

/// Joins `session` again after `pause` unless its tabs let it go, another rejoin took the place of the one after round
/// `round`, or the connection itself went, whose reconnect joins it (E456).
fn rejoin_later(cx: &dyn Host, session: SessionId, pause: Duration, round: u64) {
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
pub(super) fn may_rest(cx: &dyn Host, session: SessionId) -> bool {
    let unclear = (cx.server_agents().mirrors).with(session, |mirror| mirror.holds_unclear());
    on_server(session) && unclear == Some(false) && !cx.session_needed(session)
}
