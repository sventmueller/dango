//! The user's own app on this machine among the clients.

use std::sync::Arc;

use ide_wire::capability::CENTRAL;
use ide_wire::{Content, Event as Told};

use crate::clients::Client;
use crate::hub::Hub;
use crate::origin::Origin;

/// Whether client `client` is the user's own app on this machine, which alone reaches the central workspace: no device, no
/// other server, no agent and no command line. One that moved to a server without a Mac's app is reached by the app on
/// the user's Mac, over ssh or as a paired Mac.
pub(crate) fn reaches_central(hub: &Hub, client: u64) -> bool {
    let on_a_mac = hub.central().is_born();
    let may = |client: &Arc<dyn Client>| match client.origin() {
        // An iPhone only ever comes over the network.
        Origin::Local => (client.info()).is_some_and(|info| info.kind != ide_wire::ClientKind::Phone),
        origin => !on_a_mac && origin.is_the_users(),
    };
    let can = |client: Arc<dyn Client>| client.can(CENTRAL) && may(&client);
    hub.connected().get(client).is_some_and(can) && hub.central().is_kept() && crate::linked::may_manage(hub, client)
}

/// Tells the user's own app `event` of `addon`.
pub(crate) fn tell(hub: &Hub, addon: &str, event: &Content) {
    for (id, client) in hub.connected().with_windows_by_id() {
        if client.can(addon) && reaches_central(hub, id) {
            client.send_event(Told::Addon {
                addon: addon.to_owned(),
                event: event.clone(),
            });
        }
    }
}
