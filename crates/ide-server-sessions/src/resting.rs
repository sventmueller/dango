//! The tabs that rest on sessions asleep in their servers (E453): what became of those sessions is read from the server
//! whenever it may have changed, and told to the tabs.

use std::path::Path;
use std::sync::Arc;

use ide_agent_host::reach::{Rested, Sleeper};
use ide_session::SessionId;

use super::asleep::{Look, Server, ask};
use super::hop::{off_main, on_main};
use crate::Host;

/// Has tabs rest on the session `resume` where the server for `folder` keeps it asleep, and reads its conversation for
/// them.
pub(super) fn rest(cx: &dyn Host, folder: &Path, resume: &str) -> Option<Sleeper> {
    let server = ide_remote::registry::bin_for(folder);
    let sleeper = cx.server_agents().asleep.rest(server.clone(), resume)?;
    look(cx, server);
    Some(sleeper)
}

/// The app's `session` sleeps in its server as `there`: its tabs, which do not need it now, rest on it instead of
/// following it.
pub(super) fn fell_asleep(cx: &dyn Host, session: SessionId, there: u64, resume: String) {
    let agents = cx.server_agents();
    let server = agents.hosts.bin(session);
    agents.let_go(session);
    let sleeper = agents.asleep.rest_on(server.clone(), there, resume);
    cx.session_rests(session, &sleeper);
    look(cx, server);
}

/// The session `there` of `server` has news: one that tabs rest on may have been woken, which the server's list tells
/// (R165).
pub(super) fn fed(cx: &dyn Host, server: &Server, there: u64) {
    if cx.server_agents().asleep.rests_in(server, Some(there)) {
        look(cx, server.clone());
    }
}

/// The app reached `server` again: what happened meanwhile to the sessions tabs rest on is read again.
pub(super) fn connected(cx: &dyn Host, server: Server) {
    cx.server_agents().asleep.forget(&server);
    if cx.server_agents().asleep.rests_in(&server, None) {
        look(cx, server);
    }
}

/// The open connection to `server`.
pub(super) fn client(cx: &dyn Host, server: &Server) -> Option<Arc<ide_server_client::Client>> {
    match server {
        None => cx.client(),
        Some(bin) => cx.server_agents().hosts.client(bin),
    }
}

/// Reads off the main thread what became of the sessions of `server` tabs rest on and tells the tabs.
fn look(cx: &dyn Host, server: Server) {
    let asleep = &cx.server_agents().asleep;
    let Some(client) = client(cx, &server) else {
        return;
    };
    if !asleep.begin(&server) {
        return;
    }
    let (back, resting) = (cx.back(), asleep.of(&server));
    let then = on_main(move |found: Option<Look>| {
        back.with(|cx| looked(cx, server, found));
    });
    off_main(move || then(ask(&*client, &resting)));
}

fn looked(cx: &dyn Host, server: Server, found: Option<Look>) {
    let asleep = &cx.server_agents().asleep;
    let again = asleep.went(&server, found.as_ref().is_none_or(|found| found.missed));
    if let Some(found) = found {
        for (sleeper, now) in asleep.took(&server, &found.entries) {
            cx.session_rested(&sleeper, &now);
        }
        for (resume, thread) in found.threads {
            let sleeper = Sleeper {
                server: server.clone(),
                resume,
            };
            if asleep.rests(&sleeper) {
                cx.session_rested(&sleeper, &Rested::Sleeps(thread));
            }
        }
    }
    if asleep.over(&server) {
        return look(cx, server);
    }
    let Some((pause, look)) = again else { return };
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            let asleep = &cx.server_agents().asleep;
            if asleep.is_due(&server, look) && asleep.rests_in(&server, None) {
                self::look(cx, server);
            }
        });
    });
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
