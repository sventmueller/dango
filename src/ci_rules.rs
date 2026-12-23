//! The user's CI host rules as the servers get them: with each new connection and after each change, so a server knows
//! them while no Mac is connected, also one without a Software Factory (E494).

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_ci::wire::Call;
use ide_server::Client;
use ide_wire::capability::CI;

use crate::ci_panel::CI_HOSTS;
use crate::context::AppContext;

/// How long a server may take to answer.
const ASK: Duration = Duration::from_secs(10);

/// Tells the server that `client` reaches the rules, unless it is of a version without them. Blocks, so never on the
/// main thread.
pub(crate) fn tell(client: &Client) {
    if !client.can(CI) {
        return;
    }
    // The time rises across launches and between the user's Macs.
    let revision = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    let entries = ide_core::settings::Settings::load_user().get(&CI_HOSTS);
    if let Err(why) = client.addon(CI, &Call::HostRules { revision, entries }, ASK) {
        ide_core::diag::report("telling a server the CI host rules", format!("{why:?}"));
    }
}

/// The settings `names` changed: every connected server hears the rules when they are among them.
pub(crate) fn settings_changed(cx: &AppContext, names: &[String]) {
    if names.iter().any(|name| name == CI_HOSTS.declared().name) {
        let clients = cx
            .server()
            .client()
            .into_iter()
            .chain(crate::server_agents::host_clients(cx));
        clients.for_each(tell_aside);
    }
}

/// [`tell`] on a thread of its own.
pub(crate) fn tell_aside(client: Arc<Client>) {
    crate::server_link::off_main(move || tell(&client));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_without_a_factory_takes_the_rules_and_keeps_them() {
        let dir = ide_core::testing::Scratch::new("ci-rules");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        hub.keep_tabs(dir.path().join("server-state.json"));
        ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
        let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
        tell(&client);
        assert!(dir.path().join("server-ci-hosts.json").exists());
    }
}
