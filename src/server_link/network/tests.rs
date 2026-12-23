use std::sync::Arc;

use ide_wire::NetworkState;

use super::*;

/// A served hub whose network book lives in the scratch folder, and a Mac client of it.
fn served(name: &str) -> (ide_core::testing::Scratch, Client) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    hub.network().place(dir.path().join("network"));
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    (dir, client)
}

fn state(listen: Listen) -> NetworkState {
    NetworkState {
        settings: NetworkSettings {
            listen,
            port: 4242,
            local_network: false,
        },
        listening: Vec::new(),
        fingerprint: String::new(),
        pairing: None,
        revoked: Vec::new(),
    }
}

#[test]
fn allowing_the_listener_changes_only_whether_it_listens() {
    let off = listening(state(Listen::Automatic).settings, false);
    assert_eq!(
        off,
        NetworkSettings {
            listen: Listen::Off,
            port: 4242,
            local_network: false,
        }
    );
    let on = listening(off, true);
    assert_eq!(
        on,
        NetworkSettings {
            listen: Listen::Automatic,
            port: 4242,
            local_network: false,
        }
    );
}

#[test]
fn the_local_network_is_turned_on_beside_the_rest_and_outlasts_the_listener() {
    let settings = state(Listen::Automatic).settings;
    let on = in_local_network(settings.clone(), true);
    assert_eq!(
        (on.local_network, on.port, &on.listen),
        (true, 4242, &Listen::Automatic)
    );
    assert!(listening(listening(on.clone(), false), true).local_network);
    assert_eq!(in_local_network(on, false), settings);
}

#[test]
fn the_listener_and_devices_read_as_the_server_keeps_them() {
    let (_dir, client) = served("net-read");
    let read_first = read(&client).expect("the server reports its listener");
    assert!(read_first.devices.is_empty(), "nothing is paired yet");
    let settings = read_first.state.settings;
    let changed = client.call(Call::SetNetwork(listening(settings.clone(), false)), super::super::ASK);
    assert!(matches!(changed, Ok(Reply::Network(_))), "{changed:?}");
    let read_again = read(&client).expect("the server still reports its listener");
    assert_eq!(read_again.state.settings, listening(settings, false));
}

#[test]
fn without_a_server_nothing_is_asked_and_the_known_listener_stays() {
    let cx = AppContext::default();
    refresh(&cx);
    open_pairing(&cx);
    revoke(&cx, "device");
    allow(&cx, true);
    allow_local(&cx, true);
    assert!(cx.server().network().is_none());
    *cx.server().network.borrow_mut() = Some(Network {
        state: state(Listen::Automatic),
        devices: Vec::new(),
    });
    allow(&cx, false);
    let known = cx.server().network().expect("the listener as reported last");
    assert_eq!(
        known.state.settings.listen,
        Listen::Automatic,
        "only the server's report changes it"
    );
}
