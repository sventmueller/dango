//! Where a connection comes from, kept in `ide-server-common` for the crates of the server and its client.

pub(crate) use ide_server_common::origin::*;

/// The user at the server's own machine, for tests.
#[cfg(test)]
pub(crate) fn local() -> ide_thread::actor::Actor {
    Origin::Local.actor()
}

/// A client at the server's own machine, for tests.
#[cfg(test)]
pub(crate) fn client() -> Asker {
    Origin::Local.asker()
}
