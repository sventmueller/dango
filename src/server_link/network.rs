//! The server's network listener and paired devices for the settings' Server page (E293): read with the server's
//! state, changed by the page's switch and buttons.

use ide_server::Client;
use ide_wire::{Call, DeviceInfo, Listen, NetworkSettings, NetworkState, Reply};

use crate::context::AppContext;

/// The listener and the devices as the server reported them last.
#[derive(Debug, Clone)]
pub(crate) struct Network {
    pub(crate) state: NetworkState,
    pub(crate) devices: Vec<DeviceInfo>,
}

/// Has the settings show the devices anew, as which iPhones may connect changed.
pub(crate) fn show(_cx: &AppContext) {
    super::changed();
}

/// Reads the listener and the devices anew, off the main thread.
pub(super) fn refresh(cx: &AppContext) {
    let Some(client) = cx.server().client() else { return };
    let back = cx.back();
    super::off_main(move || {
        let network = read(&client);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                *cx.server().network.borrow_mut() = network;
                super::changed();
            });
        });
    });
}

/// The listener and the devices as the server reports them now; blocks, and `None` while it reports no listener.
fn read(client: &Client) -> Option<Network> {
    let state = match client.call(Call::Network, super::ASK) {
        Ok(Reply::Network(state)) => Some(state),
        _ => None,
    };
    let devices = match client.call(Call::Devices, super::ASK) {
        Ok(Reply::Devices(list)) => list.devices,
        _ => Vec::new(),
    };
    state.map(|state| Network { state, devices })
}

/// Asks the server for a new pairing code.
pub(crate) fn open_pairing(cx: &AppContext) {
    ask(cx, Call::PairingCode);
}

/// Asks the server to forget the device `id`, and lets the iPhone it belongs to in nowhere new.
pub(crate) fn revoke(cx: &AppContext, id: &str) {
    crate::companion::grant::revoked(cx, id);
    ask(cx, Call::RevokeDevice { id: id.to_string() });
}

/// Allows the listener, or turns it off for good.
pub(crate) fn allow(cx: &AppContext, allowed: bool) {
    let Some(network) = cx.server().network() else { return };
    ask(cx, Call::SetNetwork(listening(network.state.settings.clone(), allowed)));
}

/// `settings` with the listener allowed or turned off for good.
fn listening(mut settings: NetworkSettings, allowed: bool) -> NetworkSettings {
    settings.listen = if allowed { Listen::Automatic } else { Listen::Off };
    settings
}

/// Has the listener take connections in the local network as well, or no longer (E499).
pub(crate) fn allow_local(cx: &AppContext, allowed: bool) {
    let Some(network) = cx.server().network() else { return };
    ask(
        cx,
        Call::SetNetwork(in_local_network(network.state.settings.clone(), allowed)),
    );
}

/// `settings` with the listener in the local network as well, or not.
fn in_local_network(mut settings: NetworkSettings, allowed: bool) -> NetworkSettings {
    settings.local_network = allowed;
    settings
}

/// Sends `call` off the main thread and reads the listener anew once it was answered.
fn ask(cx: &AppContext, call: Call) {
    let Some(client) = cx.server().client() else { return };
    let back = cx.back();
    super::off_main(move || {
        let _ = client.call(call, super::ASK);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| refresh(cx));
        });
    });
}

#[cfg(test)]
mod tests;
