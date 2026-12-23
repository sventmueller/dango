//! What the app keeps of the sessions servers run for its tabs, and what follows from it alone.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use ide_agent_host::reach::Link;
use ide_session::SessionId;
use ide_wire::SERVER_SESSIONS;

use super::asleep::Asleep;
use super::hosts::{Hosts, is_remote};
use super::index::Index;
use super::lane::Lanes;
use super::mirror::Mirrors;
use super::numbers;
use super::pulse::Watch;

/// What the app keeps of the sessions servers run for its tabs.
#[derive(Default)]
pub struct Agents {
    pub(super) mirrors: Mirrors,
    pub(super) lanes: Lanes,
    /// The sessions the app's server runs by the agent's id of each.
    pub(super) index: Index,
    /// The sessions tabs rest on while they sleep in their server (E453).
    pub(super) asleep: Asleep,
    /// The server's sessions this app run started, joined or ended; a start joins only one that outlived an earlier
    /// run, since another tab may follow the same agent session and an ended one may not have stopped yet.
    pub(super) known: RefCell<HashSet<SessionId>>,
    /// The sessions in the app's registry because no server took them (E434).
    pub(super) fallback: RefCell<HashSet<SessionId>>,
    /// The app's server's number of a session that changed it as the server started again (E426).
    pub(super) moved: RefCell<HashMap<SessionId, u64>>,
    /// The servers of remote workspaces' machines and their sessions.
    pub(super) hosts: Hosts,
    pub(super) health: Watch,
}

/// Whether `session` is one of the servers' agent sessions rather than the app's own.
pub(super) fn on_server(session: SessionId) -> bool {
    session.get() > SERVER_SESSIONS
}

/// Whether `session` runs in the app's own server: one of its agent sessions or of its factory's (E289).
pub(super) fn of_own_server(session: SessionId) -> bool {
    let factory = numbers::is_factory(session) && !numbers::is_host_factory(session);
    (on_server(session) && !is_remote(session)) || factory
}

impl Agents {
    /// The app's id of the session the app's server numbers `id`.
    pub(super) fn app_id(&self, id: u64) -> SessionId {
        (self.moved.borrow().iter())
            .find(|(_, there)| **there == id)
            .map_or_else(|| SessionId::new(id), |(session, _)| *session)
    }

    /// How the tabs reach `session`.
    pub(super) fn link_of(&self, session: SessionId) -> Link {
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
    pub(super) fn moved_to(&self, session: SessionId, there: u64) {
        if is_remote(session) {
            return self.hosts.moved(session, there);
        }
        let mut moved = self.moved.borrow_mut();
        if there == session.get() {
            moved.remove(&session);
        } else {
            moved.insert(session, there);
        }
    }

    /// Lets go of what the app keeps of the factories' sessions that no tab follows any more; the sessions run on. A tab
    /// that owns a session ends it instead.
    pub(super) fn release_unfollowed(&self) {
        let unfollowed = |session: SessionId| {
            numbers::is_factory(session) && self.mirrors.with(session, |mirror| mirror.is_unfollowed()) == Some(true)
        };
        for session in self.mirrors.sessions(numbers::is_factory) {
            if unfollowed(session) {
                self.mirrors.remove(session);
                self.lanes.close(session);
            }
        }
    }

    /// Lets `session` go here while it stays as it is in its server, so a start joins it there again.
    pub(super) fn let_go(&self, session: SessionId) {
        self.mirrors.remove(session);
        self.hosts.forget(session);
        self.moved.borrow_mut().remove(&session);
        self.known.borrow_mut().remove(&session);
        self.lanes.close(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::Mirror;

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
            let mut mirror = Mirror::default();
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
