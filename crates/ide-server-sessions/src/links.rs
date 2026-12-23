//! The connections to the servers as the tabs on their sessions see them: found, lost or being built again (E425, E426,
//! E434), and what a server listed of its sessions.

use std::path::Path;

use ide_agent_host::reach::Link;
use ide_core::explain::Explained;
use ide_session::SessionId;

use super::agents::of_own_server;
use super::following::rejoin_all;
use super::hop::{off_main, on_main};
use super::{index, resting};
use crate::Host;

/// The server of the machine whose stand-ins are in `bin`, or the app's, listed its sessions as `entries` beside its
/// tabs.
pub fn listed(cx: &dyn Host, bin: Option<&Path>, entries: &[ide_wire::SessionEntry]) {
    (cx.server_agents().asleep).listed(&bin.map(Path::to_path_buf), entries);
}

/// Whether session `there` of that server was asleep when it listed its sessions last (E453).
pub fn sleeps(cx: &dyn Host, bin: Option<&Path>, there: u64) -> bool {
    (cx.server_agents().asleep).sleeps(&bin.map(Path::to_path_buf), there)
}

/// The app found its server again: every session the tabs follow there is joined again (E426).
pub fn connected(cx: &dyn Host) {
    let agents = cx.server_agents();
    agents.index.reset();
    rejoin_all(cx, agents.mirrors.sessions(of_own_server));
    resting::connected(cx, None);
}

/// Whether one of the sessions `of` says is still to be joined on its connection.
pub fn joining(cx: &dyn Host, of: impl Fn(SessionId) -> bool) -> bool {
    let mirrors = &cx.server_agents().mirrors;
    let open = |session: SessionId| mirrors.with(session, |mirror| mirror.rejoins.is_open()) == Some(true);
    mirrors.sessions(of).into_iter().any(open)
}

/// [`joining`] for the sessions of the app's own server.
pub fn joining_own(cx: &dyn Host) -> bool {
    joining(cx, of_own_server)
}

/// The connection to the app's server ended: the tabs on its sessions show that the app connects again.
pub fn disconnected(cx: &dyn Host) {
    cx.server_agents().index.reset();
    cx.server_agents().asleep.forget(&None);
    relink(cx, of_own_server, |_| Link::Reconnecting);
}

/// The connection to the machine's server that runs the order sessions `of` says ended: their tabs show that the app
/// connects again, or that it found no server, for `failed` where that is of another version.
pub fn factory_disconnected(cx: &dyn Host, of: impl Fn(SessionId) -> bool, failed: Option<Option<Explained>>) {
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
pub fn factory_connected(cx: &dyn Host, of: impl Fn(SessionId) -> bool) {
    rejoin_all(cx, cx.server_agents().mirrors.sessions(of));
}

/// Whether tabs follow one of the sessions `of` says.
pub fn follows(cx: &dyn Host, of: impl Fn(SessionId) -> bool) -> bool {
    !cx.server_agents().mirrors.sessions(of).is_empty()
}

/// The app found no server to talk to: the tabs on its sessions show that, or that it speaks another protocol (E434).
pub fn unreachable(cx: &dyn Host, mismatch: Option<Explained>) {
    relink(cx, of_own_server, |link| match (&mismatch, link) {
        (_, Link::Missing) => Link::Missing,
        (Some(why), _) => Link::Mismatch(why.clone()),
        (None, _) => Link::Lost,
    });
}

/// Sets how the tabs reach each session `of` says to what `to` makes of it.
fn relink(cx: &dyn Host, of: impl Fn(SessionId) -> bool, to: impl Fn(&Link) -> Link) {
    let agents = cx.server_agents();
    for session in agents.mirrors.sessions(of) {
        agents.mirrors.with(session, |mirror| mirror.link = to(&mirror.link));
        cx.session_link_changed(session);
    }
}

/// Whether tabs wait for the app's server to answer again.
pub(super) fn waits_for_server(cx: &dyn Host) -> bool {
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

/// The connected server told that the list of its sessions is at `revision`.
pub fn sessions_changed(cx: &dyn Host, revision: u64) {
    cx.server_agents().index.heard(revision);
}

/// Runs `then` once the app knows the sessions its server runs, read off the main thread (E430).
pub(super) fn ready(cx: &dyn Host, then: Box<dyn FnOnce()>) {
    let Some(client) = cx.client() else {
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
    off_main(move || read(index::list(&client)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_wire::SERVER_SESSIONS;

    use crate::mirror::Mirror;
    use crate::numbers;

    #[test]
    fn a_lost_connection_shows_in_the_tabs_of_the_own_servers_sessions_alone() {
        let host = crate::testing::TestHost::default();
        let (own, there) = (
            SessionId::new(SERVER_SESSIONS + 7),
            numbers::session_of(0, ide_wire::FACTORY_SESSIONS + 7),
        );
        for session in [own, there] {
            host.server_agents().mirrors.insert(session, Mirror::default());
        }
        disconnected(&host);
        assert_eq!(host.take_told(), [format!("link {}", own.get())]);
        assert_eq!(host.server_agents().link_of(own), Link::Reconnecting);
        assert_eq!(host.server_agents().link_of(there), Link::Here);
        unreachable(&host, None);
        crate::check_health(&host);
        assert_eq!(
            host.take_told(),
            [
                format!("link {}", own.get()),
                "look after a pause".into(),
                "retry unclear".into()
            ],
            "a tab waits for the server, so it is looked for again"
        );
    }
}
