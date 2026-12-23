//! The app's numbers of the factories' sessions in servers: the own server's as it numbers them, each remote machine's
//! in a range of its own, all apart from the servers' agent sessions.

use ide_session::SessionId;
use ide_wire::{FACTORY_SESSIONS, SERVER_SESSIONS};

/// Where the AI tabs' numbers of remote machines' order sessions begin, above the own server's.
const HOSTS_SESSIONS: u64 = FACTORY_SESSIONS + (1 << 46);
/// How many numbers each machine's order sessions get.
const SLOT_SIZE: u64 = 1 << 32;

/// Whether `session` is one of a factory's in a server, the own one's or a remote machine's.
pub fn is_factory(session: SessionId) -> bool {
    (FACTORY_SESSIONS..=SERVER_SESSIONS).contains(&session.get())
}

/// Whether `session` is one of a remote machine's factory's.
pub fn is_host_factory(session: SessionId) -> bool {
    there_of(session).is_some()
}

/// The tabs' number of the session `id` of the machine in `slot`.
pub fn session_of(slot: u64, id: u64) -> SessionId {
    SessionId::new(HOSTS_SESSIONS + slot * SLOT_SIZE + id.saturating_sub(FACTORY_SESSIONS))
}

/// The slot and the number there of the tabs' session `session`, when a remote machine runs it.
pub fn there_of(session: SessionId) -> Option<(u64, u64)> {
    let rest = session.get().checked_sub(HOSTS_SESSIONS)?;
    (session.get() < SERVER_SESSIONS).then_some((rest / SLOT_SIZE, FACTORY_SESSIONS + rest % SLOT_SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_machine_numbers_its_sessions_apart_from_the_own_server() {
        let own = SessionId::new(FACTORY_SESSIONS + 5);
        assert_eq!(there_of(own), None);
        let number = |id| FACTORY_SESSIONS + id;
        assert_eq!(there_of(session_of(0, number(5))), Some((0, number(5))));
        assert_eq!(there_of(session_of(3, number(7))), Some((3, number(7))));
        assert_ne!(session_of(0, number(7)), session_of(1, number(7)));
        assert!(session_of(1000, number(SLOT_SIZE - 1)).get() < SERVER_SESSIONS);
        assert_eq!(there_of(SessionId::new(SERVER_SESSIONS + 1)), None);
    }

    #[test]
    fn the_factories_sessions_lie_between_the_apps_and_the_servers_agents() {
        let own = SessionId::new(FACTORY_SESSIONS + 5);
        assert!(is_factory(own) && !is_host_factory(own));
        assert!(!is_factory(SessionId::new(7)));
        assert!(!is_factory(SessionId::new(SERVER_SESSIONS + 1)));
        let elsewhere = session_of(2, own.get());
        assert!(is_factory(elsewhere) && is_host_factory(elsewhere));
    }
}
