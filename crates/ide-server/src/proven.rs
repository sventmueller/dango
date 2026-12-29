//! Whose word counts as the user's own (docs/phase-40.md, R218).

use ide_core::LockRepairing;
use ide_process::Supervisor;

use crate::hub::Hub;
use crate::origin::Origin;

/// Whether client `id` is the user's own app or one of their devices, whose word counts for the connectors.
/// A device proved itself as it was paired.
pub(crate) fn is_proven(hub: &Hub, id: u64) -> bool {
    let Some(client) = hub.connected().get(id) else {
        return false;
    };
    if matches!(client.origin(), Origin::Device(_)) {
        return true;
    }
    let apps = hub.tool_server().apps.0.lock_repairing("the apps that came", |_| {});
    client.has_windows() && apps.iter().any(|app| app.id == id && app.proven)
}

/// Whether client `client` runs below an agent of this server, or on this machine in a process nobody knows. A Mac tells
/// its app by the signature, whoever started it.
pub(crate) fn is_below_an_agent(hub: &Hub, client: u64) -> bool {
    if cfg!(target_os = "macos") {
        return false;
    }
    let apps = hub.tool_server().apps.0.lock_repairing("the apps that came", |_| {});
    let pid = apps.iter().find(|app| app.id == client).map(|app| app.pid);
    match pid.filter(|pid| *pid != 0) {
        Some(pid) => Supervisor::global().agent_above(pid).is_some(),
        None => (hub.connected().get(client)).is_none_or(|client| matches!(client.origin(), Origin::Local)),
    }
}
