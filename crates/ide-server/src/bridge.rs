//! The bridge between the server and the iPhone over iCloud, as the server app starts it with its own CloudKit container.

use std::sync::Arc;

use crate::cloud;
pub use crate::cloud::companion::Identity;
use crate::hub::Hub;

/// Starts the iCloud bridge over `store` as `identity` on a thread of its own; it writes for the iPhone while the
/// store is ready, which the app learns through [`ide_companion::wire::PhoneCall::Bridge`] and then stops writing itself.
pub fn start(hub: &Arc<Hub>, store: impl cloud::Store, identity: Identity) {
    hub.companion().set_identity(identity.clone());
    let channel = hub.companion().channel();
    let weak = Arc::downgrade(hub);
    let started = std::thread::Builder::new()
        .name("server-cloud".into())
        .spawn(move || cloud::bridge::run(store, &weak, identity, channel));
    if let Err(error) = started {
        eprintln!("ide-server: no thread for iCloud: {error}");
    }
}

/// Lets a running iCloud bridge read the commands at once, as a push about one asks.
pub fn wake(hub: &Hub) {
    hub.companion().changed();
}

#[cfg(test)]
mod tests;
