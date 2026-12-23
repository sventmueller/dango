//! One connection to this Mac's server, as work done for it keeps it: what comes back after it ended is dropped, so an
//! answer of a server that is gone never shows as one of the server that followed.

use std::rc::Rc;
use std::sync::Arc;

use ide_server::Client;

use crate::window::AppContext;
use crate::window::Back;

/// A connection, by the count it was given as it opened.
#[derive(Clone)]
pub(crate) struct Connection {
    back: Back,
    generation: u64,
}

impl Connection {
    /// Counts the connection that opens now, or that none is open any more, so what an earlier one answers is dropped.
    pub(super) fn begin(cx: &AppContext) -> Connection {
        let generation = cx.server().generation.get() + 1;
        cx.server().generation.set(generation);
        Connection {
            back: cx.back(),
            generation,
        }
    }

    /// The open connection and the client over it.
    pub(crate) fn open(cx: &AppContext) -> Option<(Arc<Client>, Connection)> {
        let client = cx.server().client()?;
        let generation = cx.server().generation.get();
        let back = cx.back();
        Some((client, Connection { back, generation }))
    }

    /// The count the connection was given as it opened.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Runs `apply` unless the connection ended since.
    pub(crate) fn apply(&self, cx: &Rc<AppContext>, apply: impl FnOnce(&Rc<AppContext>)) {
        if cx.server().generation.get() == self.generation {
            apply(cx);
        }
    }

    /// Runs `apply` on the main thread unless the connection ended since; from any thread.
    pub(crate) fn apply_soon(&self, apply: impl FnOnce(&Rc<AppContext>) + Send + 'static) {
        let connection = self.clone();
        ide_core::main_thread::main_soon(move || connection.apply_now(apply));
    }

    /// As [`Connection::apply`], on the main thread already but without the app context.
    pub(crate) fn apply_now(&self, apply: impl FnOnce(&Rc<AppContext>)) {
        self.back.with(|cx| self.apply(cx, apply));
    }
}

/// Asks the server of the open connection off the main thread and has `apply` take the answer on it, unless the
/// connection ended meanwhile.
pub(crate) fn ask<T: Send + 'static>(
    cx: &AppContext,
    ask: impl FnOnce(&Arc<Client>) -> T + Send + 'static,
    apply: impl FnOnce(&Rc<AppContext>, T) + Send + 'static,
) {
    let Some((client, connection)) = Connection::open(cx) else {
        return;
    };
    super::off_main(move || {
        let answer = ask(&client);
        drop(client);
        connection.apply_soon(move |cx| apply(cx, answer));
    });
}

#[cfg(test)]
mod tests {
    use super::super::{network, took_status};
    use super::*;

    fn context() -> Rc<AppContext> {
        let cx = AppContext::default();
        cx.unbind();
        Rc::new(cx)
    }

    #[test]
    fn an_answer_counts_only_while_its_connection_is_open() {
        let cx = context();
        let first = Connection::begin(&cx);
        let mut applied = Vec::new();
        first.apply(&cx, |_| applied.push("open"));
        let second = Connection::begin(&cx);
        first.apply(&cx, |_| applied.push("late"));
        second.apply(&cx, |_| applied.push("next"));
        assert_eq!(applied, ["open", "next"]);
    }

    #[test]
    fn a_late_answer_leaves_the_state_of_the_next_server_alone() {
        let cx = context();
        let gone = Connection::begin(&cx);
        let next = Connection::begin(&cx);
        let named = |version: &str| {
            Some(ide_wire::Status {
                version: version.into(),
                ..ide_wire::Status::default()
            })
        };
        next.apply(&cx, |cx| took_status(cx, named("next")));
        gone.apply(&cx, |cx| took_status(cx, named("gone")));
        let listening = network::Network {
            state: ide_wire::NetworkState {
                settings: ide_wire::NetworkSettings {
                    listen: ide_wire::Listen::Off,
                    port: 1,
                    local_network: false,
                },
                listening: Vec::new(),
                fingerprint: String::new(),
                pairing: None,
                revoked: Vec::new(),
            },
            devices: Vec::new(),
        };
        gone.apply(&cx, |cx| network::took(cx, Some(listening)));
        assert_eq!(
            cx.server().status().map(|status| status.version).as_deref(),
            Some("next")
        );
        assert!(cx.server().network().is_none());
    }

    #[test]
    fn without_a_connection_nothing_is_asked() {
        let cx = context();
        assert!(Connection::open(&cx).is_none());
    }
}
