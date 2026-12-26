//! The servers only the direct way leads to: a Linux server has no access to iCloud (docs/phase-22.md, E304), so what
//! is meant for it waits for it rather than for iCloud, and the app looks for it again soon once it stopped answering.

use ide_companion::Workspace;
use ide_wire_net::Fingerprint;
use ide_wire_types::Refusal;
use ide_wire_types::refusal::NO_COMMON_PROTOCOL;

use super::Server;
use super::route::{Route, routes};

/// Notes that it cannot be told which servers are Macs, so none counts as one until that is read again.
fn unread(why: &std::io::Error) {
    crate::diag::failed("reading which servers are Macs", why);
}

/// The `sessions` iCloud may name, those of the Macs known to read it.
pub(crate) fn for_icloud(sessions: Vec<String>) -> Vec<String> {
    (super::known_ids().inspect_err(unread)).map_or_else(|_| Vec::new(), |ids| ids.of_macs(sessions))
}

/// Takes in which of `servers`, the paired ones, were Linux servers in an earlier run, each with the prefix of its ids,
/// until every one was tried in this run; only under ids the server could answer under now.
pub(crate) fn were_direct_only(kept: &[(String, Fingerprint)], servers: &[Server]) {
    if kept.is_empty() || routes().settled() {
        return;
    }
    let Ok(ids) = super::known_ids().inspect_err(unread) else {
        return;
    };
    for (prefix, lone) in kept {
        let Some(server) = servers.iter().find(|server| server.fingerprint() == *lone) else {
            continue;
        };
        let holders = servers.iter().filter(|known| known.prefix.as_deref() == Some(prefix));
        if ids.may_use(holders, server, "", prefix) {
            routes().was_direct_only(prefix, *lone);
        }
    }
}

/// Whether `error` is a refusal of what was asked, rather than of the app's version.
pub(crate) fn is_refusal(error: &std::io::Error) -> bool {
    Refusal::of_error(error).is_some_and(|refused| !refused.is(NO_COMMON_PROTOCOL))
}

/// The name of the server `workspace` runs on, `None` for one on the Mac itself.
pub(crate) fn server_of(workspace: &Workspace) -> Option<String> {
    let own = || Route::to(&workspace.id).is_direct_only().then(|| workspace.mac.clone());
    workspace.remote.clone().or_else(own)
}

/// Whether a server iCloud does not lead to stopped answering.
pub(crate) fn lost_one() -> bool {
    routes().lost_one()
}
