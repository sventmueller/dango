//! A device for the iPhone that a Mac connected to this server asks for, so the iPhone reaches the server directly
//! without a pairing code (E304); `ide-server grant` and the Mac app's own server both make it here.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use ide_companion::{GRANT_DEVICE, Grant, GrantKey};
use ide_wire::{Call, Listen, NetworkState, Reply};

use crate::Client;

const ASK: Duration = Duration::from_secs(5);

/// A new device for the iPhone on the server at `client`, which the iPhone knows as `name`; `None` when the iPhone
/// already holds one for this server (`granted` lists the fingerprints of those) or could not reach it, since the
/// server listens only on the loopback here or not at all.
pub fn grant(client: &Client, name: &str, granted: &[String]) -> Result<Option<Grant>, String> {
    let Reply::Network(state) = ask(client, Call::Network)? else {
        return Err("unexpected answer".to_string());
    };
    let addresses = tailnet(&ide_wire::listen_addresses(), state.settings.port);
    if !wanted(&state, &addresses, granted) {
        return Ok(None);
    }
    let call = Call::PairDevice {
        name: GRANT_DEVICE.to_string(),
    };
    let Reply::Paired(credentials) = ask(client, call)? else {
        return Err("unexpected answer".to_string());
    };
    Ok(Some(Grant {
        name: name.to_string(),
        addresses,
        credentials: GrantKey {
            device: credentials.device,
            key: credentials.key,
            fingerprint: credentials.fingerprint,
        },
    }))
}

/// Whether the iPhone needs a device for the server in `state` that listens at `addresses`.
fn wanted(state: &NetworkState, addresses: &[String], granted: &[String]) -> bool {
    state.settings.listen != Listen::Off && !addresses.is_empty() && !granted.contains(&state.fingerprint)
}

/// The tailnet ones of `addresses` with `port`, as the iPhone dials them.
fn tailnet(addresses: &[IpAddr], port: u16) -> Vec<String> {
    (addresses.iter())
        .filter(|address| ide_wire::is_tailnet(**address))
        .map(|address| SocketAddr::new(*address, port).to_string())
        .collect()
}

fn ask(client: &Client, call: Call) -> Result<Reply, String> {
    match client.call(call, ASK) {
        Ok(Reply::Refused { reason }) => Err(reason),
        Ok(reply) => Ok(reply),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use ide_wire::NetworkSettings;

    use super::*;

    fn state(listen: Listen) -> NetworkState {
        NetworkState {
            settings: NetworkSettings { listen, port: 7341 },
            listening: Vec::new(),
            fingerprint: "ff".into(),
            pairing: None,
        }
    }

    #[test]
    fn only_the_tailnet_addresses_go_to_the_iphone_with_the_port() {
        let addresses = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(100, 121, 223, 42)),
            IpAddr::V6(Ipv6Addr::new(0xfd7a, 0x115c, 0xa1e0, 0, 0, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2)),
        ];
        assert_eq!(
            tailnet(&addresses, 7341),
            ["100.121.223.42:7341", "[fd7a:115c:a1e0::1]:7341"]
        );
    }

    #[test]
    fn a_device_is_made_once_and_only_where_the_iphone_can_reach_the_server() {
        let reachable = ["100.64.0.1:7341".to_string()];
        assert!(wanted(&state(Listen::Automatic), &reachable, &[]));
        assert!(
            !wanted(&state(Listen::Automatic), &reachable, &["ff".into()]),
            "the iPhone holds one already, or the user revoked it"
        );
        assert!(!wanted(&state(Listen::Off), &reachable, &[]), "network access is off");
        assert!(!wanted(&state(Listen::Automatic), &[], &[]), "no tailnet here");
    }
}
