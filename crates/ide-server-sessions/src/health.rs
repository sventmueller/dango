//! The heartbeat of the app's connections to servers (E434): every little while, and at once after the Mac woke up,
//! each connection is asked whether its server still answers; one that does not is let go and built again, the tabs
//! on its sessions showing that meanwhile. A server that stays away is looked for again with a growing pause (E425).
//! The connections are asked from a thread of their own ([`super::pulse`]).

use std::sync::Arc;
use std::time::Duration;

use ide_server_client::Client;

use super::hop::on_main;
use super::links::waits_for_server;
use super::served::Served;
use crate::Host;

/// How often a connection is asked whether its server answers.
const BEAT: Duration = Duration::from_secs(20);

/// Has the heartbeat ask `client`'s server from now on; `silent` hears on the main thread that it stopped answering.
pub fn follow(cx: &dyn Host, client: &Arc<Client>, silent: impl FnOnce(&dyn Host, Arc<Client>) + 'static) {
    let back = cx.back();
    let silent = on_main(move |client| {
        back.with(|cx| silent(cx, client));
    });
    let health = &cx.server_agents().health;
    health.pulse.follow(client, silent);
    if let Some(at_once) = health.at_once.get() {
        let _ = at_once.send(());
    }
}

/// Starts the heartbeat, once, as the app launches.
pub fn watch(cx: &dyn Host) {
    let watch = &cx.server_agents().health;
    match watch.pulse.start(BEAT) {
        Ok(at_once) => {
            let _ = watch.at_once.set(at_once);
        }
        Err(error) => ide_core::diag::report("server", format!("no thread for the heartbeat: {error}")),
    }
    beat(cx);
}

/// Looks after what waits for a server now and again after the next beat.
fn beat(cx: &dyn Host) {
    tend(cx);
    let back = cx.back();
    ide_core::main_thread::main_after(BEAT, move || {
        back.with(|cx| beat(cx));
    });
}

/// Asks every connection at once, as after the Mac woke up, and looks after what waits for a server.
pub fn check(cx: &dyn Host) {
    if let Some(at_once) = cx.server_agents().health.at_once.get() {
        let _ = at_once.send(());
    }
    tend(cx);
}

/// Looks for the app's server again where tabs wait for it, and asks after the prompts and the handles' changes whose
/// outcome stayed unclear (E424).
fn tend(cx: &dyn Host) {
    if cx.client().is_none() && waits_for_server(cx) {
        cx.look_for_server_after_pause();
    }
    cx.retry_unclear();
    Served::new(cx).ask_after_unclear();
}
