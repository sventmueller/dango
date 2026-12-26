//! The way to a remote machine's server in the order the owner set (docs/phase-22.md, E292): directly over the
//! network (Tailscale, an ssh tunnel) with the device key paired earlier, else the ssh bridge, which then pairs this
//! Mac so the next connection goes directly.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_remote::Forward;
use ide_secrets::SecretStore;
use ide_server_client::Client;
use ide_server_net::{Kept, Reached, Route};
use ide_wire::{Call, ClientKind, Reply};
use serde::{Deserialize, Serialize};

use crate::hop::spawn;
use crate::hosts::NoWay;

/// How long an address may take to accept a TCP connection before the next way is tried; the main thread waits.
const KNOCK: Duration = Duration::from_millis(600);
/// How long the server there may take to say where it listens.
const ASK: Duration = Duration::from_secs(5);
/// The prefix of the keychain account with the addresses; the credentials are under `ide_server_net::keep`'s.
const ADDRESSES: &str = "server-network-addresses:";

/// What the app keeps of a machine besides its credentials: where its server listened when it was last asked over a
/// connection that led to this very target. The bare list of 1.0.48 does not read as one, since targets that differ in
/// their port alone shared it.
#[derive(Debug, Serialize, Deserialize)]
struct Addresses {
    proven: Vec<String>,
}

/// The server of the machine `forward` leads to, reached directly where it was paired, else through `bridge`.
pub(super) fn reach(
    forward: &Forward,
    store: Option<&Arc<dyn SecretStore>>,
    bridge: &dyn Fn() -> std::io::Result<std::os::unix::net::UnixStream>,
) -> Result<(Client, Route), NoWay> {
    let server = forward.target.account();
    let kept = store.map(|store| Kept::new(store.as_ref(), &server));
    let addresses: Vec<String> = match store {
        Some(store) if ide_server_net::kept(store.as_ref(), &server).is_some() => {
            kept_addresses(store.as_ref(), &server)
                .into_iter()
                .filter(|address| answers(address))
                .collect()
        }
        _ => Vec::new(),
    };
    match ide_server_net::reach(
        &addresses,
        kept.as_ref().map(|kept| kept as _),
        Some(bridge),
        ClientKind::Bridge,
        ide_product::VERSION,
    ) {
        Reached::Connected {
            client,
            route,
            unpaired,
        } => {
            // Without them the bridge pairs this Mac anew.
            if unpaired
                && let Some(kept) = &kept
                && let Err(error) = kept.forget_refused()
            {
                ide_core::diag::report("remote server", format!("{server}: cannot forget the key: {error:?}"));
            }
            Ok((client, route))
        }
        Reached::OtherVersion(why) => {
            ide_core::diag::report("remote server", format!("{server}: {why}"));
            Err(NoWay::OtherVersion(Explained::of(&why)))
        }
        Reached::Unreachable(why) => {
            ide_core::diag::report("remote server", format!("{server}: {why}"));
            Err(NoWay::Missing)
        }
    }
}

/// The SHA-256 in hexadecimal of the certificate this Mac pinned for the server of the machine `forward` leads to.
pub(super) fn pinned(forward: &Forward, store: &dyn SecretStore) -> Option<String> {
    let credentials = ide_server_net::kept(store, &forward.target.account())?;
    Some(credentials.fingerprint.to_hex())
}

/// Pairs this Mac through `client`, a bridge the server trusts, and keeps the credentials and the server's network
/// addresses, so the next connection goes directly; off the main thread, since the server may take a moment.
pub(super) fn pair_for_later(client: Arc<Client>, forward: &Forward, store: Arc<dyn SecretStore>) {
    let server = forward.target.account();
    let shared = forward.target.destination();
    let host = forward.target.host.clone();
    let spawned = spawn("remote-pair", move || {
        if let Err(error) = take_over(&client, &shared, &server, store.as_ref()) {
            ide_core::diag::report(
                "remote server",
                format!("{server}: its earlier key stays unused: {error}"),
            );
        }
        if let Err(error) = pair(&client, &server, &host, store.as_ref()) {
            ide_core::diag::report("remote server", format!("{server}: not paired: {error}"));
        }
    });
    if let Err(error) = spawned {
        ide_core::diag::report("remote server", format!("cannot pair: {error}"));
    }
}

/// Moves what 1.0.48 kept under `shared`, the name without the port, to `server`, the target `client` leads to, where
/// the certificate is that of the server there; what another target proved its own stays with it.
fn take_over(client: &Client, shared: &str, server: &str, store: &dyn SecretStore) -> std::io::Result<()> {
    if shared == server || ide_server_net::kept(store, server).is_some() || !kept_addresses(store, shared).is_empty() {
        return Ok(());
    }
    let Some(held) = ide_server_net::kept(store, shared) else {
        return Ok(());
    };
    let Reply::Network(state) = client.call(Call::Network, ASK).map_err(std::io::Error::other)? else {
        return Err(std::io::Error::other("the server does not say how its network stands"));
    };
    if state.fingerprint != held.fingerprint.to_hex() {
        return Ok(());
    }
    if ide_server_net::change(store, server, None, Some(&held)).map_err(std::io::Error::other)? {
        ide_server_net::change(store, shared, Some(&held), None).map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// [`pair_for_later`] with the server called `server` on `host`. Where this Mac holds a key for the server with that
/// certificate, only the addresses are read anew, so no connection leaves a device behind there; a shared key gives way
/// to a pair registered as a Mac's, and its device goes. Where the server does not say how its network stands, nothing
/// changes, as whether the key still fits is unknown then.
fn pair(client: &Client, server: &str, host: &str, store: &dyn SecretStore) -> std::io::Result<()> {
    let state = match client.call(Call::Network, ASK).map_err(std::io::Error::other)? {
        Reply::Network(state) => state,
        _ => return Err(std::io::Error::other("the server does not say how its network stands")),
    };
    let before = ide_server_net::readable(store, server).map_err(std::io::Error::other)?;
    let held = (before.as_ref()).filter(|credentials| state.fingerprint == credentials.fingerprint.to_hex());
    let name = host_name().unwrap_or_else(|| "Mac".into());
    let stays = match held {
        Some(held) => ide_server_net::confirmed_over(client, &name, held)?,
        None => false,
    };
    let port = match stays {
        true => state.settings.port,
        false => {
            let (credentials, port) = ide_server_net::paired_over(client, &name)?;
            let kept = ide_server_net::change(store, server, before.as_ref(), Some(&credentials));
            // Another connection got credentials meanwhile, or none can be kept: the server forgets the ones made here.
            let replaced = match kept {
                Ok(true) => held.map(|held| held.device.clone()),
                _ => Some(credentials.device),
            };
            if let Some(id) = replaced {
                let replaced = Call::RevokeDevice { id };
                if let Err(error) = client.call(replaced, ASK) {
                    ide_core::diag::report("remote server", format!("{server}: the old device stays: {error}"));
                }
            }
            kept.map_err(std::io::Error::other)?;
            port
        }
    };
    keep_addresses(store, server, addresses_of(&state.listening, host, port));
    Ok(())
}

fn keep_addresses(store: &dyn SecretStore, server: &str, addresses: Vec<String>) {
    let text = serde_json::to_string(&Addresses { proven: addresses }).unwrap_or_default();
    if let Err(error) = store.set(&format!("{ADDRESSES}{server}"), &text) {
        ide_core::diag::report(
            "remote server",
            format!("{server}: cannot keep the addresses: {error:?}"),
        );
    }
}

fn kept_addresses(store: &dyn SecretStore, server: &str) -> Vec<String> {
    let lost = |why: String| ide_core::diag::report("remote server", format!("{server}: kept addresses: {why}"));
    let text = match store.get(&format!("{ADDRESSES}{server}")) {
        Ok(Some(text)) => text,
        Ok(None) => return Vec::new(),
        Err(error) => {
            lost(format!("{error:?}"));
            return Vec::new();
        }
    };
    match serde_json::from_str::<Addresses>(&text) {
        Ok(kept) => kept.proven,
        Err(error) => {
            lost(error.to_string());
            Vec::new()
        }
    }
}

/// The server's own addresses that another machine can reach, its tailnet's before the ssh host's name, which
/// Tailscale's names resolve; its loopback serves only ssh tunnels, which the user sets up.
fn addresses_of(listening: &[String], host: &str, port: u16) -> Vec<String> {
    let mut addresses: Vec<String> = listening
        .iter()
        .filter(|address| {
            address
                .parse::<SocketAddr>()
                .is_ok_and(|address| !address.ip().is_loopback())
        })
        .cloned()
        .collect();
    let named = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    if !addresses.contains(&named) {
        addresses.push(named);
    }
    addresses
}

/// Whether something accepts a TCP connection at `address` at once, so a tailnet that is down costs the main thread
/// a fraction of a second rather than the whole handshake's time.
fn answers(address: &str) -> bool {
    address
        .to_socket_addrs()
        .ok()
        .and_then(|mut found| found.next())
        .is_some_and(|found| TcpStream::connect_timeout(&found, KNOCK).is_ok())
}

/// This Mac's host name, which names it in the server's list of devices.
fn host_name() -> Option<String> {
    let system = rustix::system::uname();
    let name = system.nodename().to_string_lossy();
    Some(name.trim_end_matches(".local").to_string()).filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_server_net::Credentials;

    #[test]
    fn the_tailnet_addresses_go_first_and_the_loopback_stays_out() {
        let listening = vec!["127.0.0.1:7341".to_string(), "100.101.102.103:7341".to_string()];
        assert_eq!(
            addresses_of(&listening, "kiri", 7341),
            vec!["100.101.102.103:7341".to_string(), "kiri:7341".to_string()]
        );
    }

    fn forward(user: Option<&str>, host: &str) -> Forward {
        Forward {
            target: ide_remote::Target {
                host: host.into(),
                user: user.map(str::to_owned),
                ..Default::default()
            },
            control: "/tmp/control".into(),
            options: Vec::new(),
            base: None,
        }
    }

    fn credentials() -> Credentials {
        serde_json::from_value(serde_json::json!({
            "device": "d",
            "key": "00".repeat(32),
            "fingerprint": "00".repeat(32),
        }))
        .unwrap_or_else(|_| panic!("credentials parse"))
    }

    fn keep(store: &dyn SecretStore, server: &str, credentials: &Credentials, addresses: Vec<String>) {
        ide_server_net::keep(store, server, credentials).unwrap();
        keep_addresses(store, server, addresses);
    }

    /// A server in `dir` on a local socket, with its network folder there.
    fn serving(dir: &std::path::Path) -> (ide_wire::Endpoint, Arc<ide_server::Hub>) {
        let endpoint = ide_wire::Endpoint::new(&dir.join("s"), &dir.join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        hub.network().place(dir.join("net"));
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        (endpoint, hub)
    }

    #[test]
    fn a_mac_that_holds_a_key_registers_no_second_device_until_the_certificate_changed() {
        let (dir, other) = (
            ide_core::testing::Scratch::new("direct-pair"),
            ide_core::testing::Scratch::new("direct-pair-new"),
        );
        let (endpoint, _hub) = serving(dir.path());
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        let store = ide_secrets::Memory::default();
        let devices = |client: &Client| match client.call(Call::Devices, ASK) {
            Ok(Reply::Devices(list)) => list.devices.len(),
            other => panic!("no devices: {other:?}"),
        };
        pair(&client, "dev@kiri", "kiri", &store).unwrap();
        let first = ide_server_net::kept(&store, "dev@kiri").unwrap();
        assert_eq!(
            pinned(&forward(Some("dev"), "kiri"), &store),
            Some(first.fingerprint.to_hex())
        );
        pair(&client, "dev@kiri", "kiri", &store).unwrap();
        assert_eq!(devices(&client), 1);
        assert_eq!(ide_server_net::kept(&store, "dev@kiri"), Some(first.clone()));

        let (endpoint, _hub) = serving(other.path());
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        pair(&client, "dev@kiri", "kiri", &store).unwrap();
        assert_eq!(devices(&client), 1);
        assert_ne!(
            ide_server_net::kept(&store, "dev@kiri").unwrap().fingerprint,
            first.fingerprint
        );
    }

    #[test]
    fn what_an_earlier_app_kept_for_a_host_is_used_again_only_where_the_bridge_proved_the_server() {
        let (dir, other) = (
            ide_core::testing::Scratch::new("direct-port-a"),
            ide_core::testing::Scratch::new("direct-port-b"),
        );
        let (first, _first_hub) = serving(dir.path());
        let (second, _second_hub) = serving(other.path());
        let client = |endpoint| Client::connect(endpoint, ClientKind::Bridge, "1").unwrap();
        let (first, second) = (client(&first), client(&second));
        let store = ide_secrets::Memory::default();
        pair(&first, "dev@box", "box", &store).unwrap();
        let held = ide_server_net::kept(&store, "dev@box").unwrap();
        let old = serde_json::json!(["100.101.102.103:7341"]).to_string();
        store.set(&format!("{ADDRESSES}dev@box"), &old).unwrap();
        assert!(
            kept_addresses(&store, "dev@box").is_empty(),
            "nobody is called there unproven"
        );

        take_over(&second, "dev@box", "dev@box:2222", &store).unwrap();
        assert!(
            ide_server_net::kept(&store, "dev@box:2222").is_none(),
            "another machine"
        );
        take_over(&first, "dev@box", "dev@box:22", &store).unwrap();
        pair(&first, "dev@box:22", "box", &store).unwrap();
        assert_eq!(
            ide_server_net::kept(&store, "dev@box:22"),
            Some(held),
            "the key goes on"
        );
        assert!(!kept_addresses(&store, "dev@box:22").is_empty());
        assert!(ide_server_net::kept(&store, "dev@box").is_none());

        pair(&second, "dev@box", "box", &store).unwrap();
        take_over(&second, "dev@box", "dev@box:2222", &store).unwrap();
        assert!(
            ide_server_net::kept(&store, "dev@box").is_some(),
            "what a target proved its own stays"
        );
    }

    /// Greets one client of `endpoint` as a server does, answers its first call with `answer` and then ends the
    /// connection at whatever it asks next; gives the methods it heard.
    fn speaks_once(endpoint: &ide_wire::Endpoint, answer: serde_json::Value) -> std::thread::JoinHandle<Vec<String>> {
        use std::io::Write;
        let listening = endpoint.listen().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listening.listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let welcome = serde_json::json!({"result": {"instance": "i", "version": "1", "protocol": ide_wire::PROTOCOL,
                "capabilities": ["network", "device"]}});
            let mut answers = [welcome, answer].into_iter();
            let mut heard = Vec::new();
            while let Ok(Some(body)) = ide_process::framing::read(&mut reader) {
                let call: serde_json::Value = serde_json::from_slice(&body).unwrap();
                heard.push(call["method"].as_str().unwrap().to_owned());
                let Some(mut answer) = answers.next() else { break };
                answer["jsonrpc"] = "2.0".into();
                answer["id"] = call["id"].clone();
                let frame = ide_process::framing::frame(answer.to_string().as_bytes());
                stream.write_all(&frame).unwrap();
            }
            heard
        })
    }

    #[test]
    fn a_key_the_keychain_does_not_give_registers_no_device() {
        let dir = ide_core::testing::Scratch::new("direct-refused");
        let (endpoint, _hub) = serving(dir.path());
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        assert!(pair(&client, "kiri", "kiri", &ide_secrets::NotReady).is_err());
        let Ok(Reply::Devices(list)) = client.call(Call::Devices, ASK) else {
            panic!("no devices");
        };
        assert!(list.devices.is_empty());
    }

    #[test]
    fn a_pair_changes_nothing_while_the_state_of_the_network_is_unknown() {
        let dir = ide_core::testing::Scratch::new("direct-unknown");
        let store = ide_secrets::Memory::default();
        let held = credentials();
        keep(&store, "kiri", &held, vec!["100.101.102.103:7341".into()]);
        let before = store.get(&format!("{ADDRESSES}kiri")).unwrap();
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let busy = serde_json::json!({"error": {"code": -32000, "message": "later", "data": {"code": "busy", "passing": true}}});
        let server = speaks_once(&endpoint, busy);
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        assert!(pair(&client, "kiri", "kiri", &store).is_err());
        drop(client);
        assert_eq!(
            server.join().unwrap(),
            ["connection/hello", "network/status"],
            "no new device is asked for and none revoked"
        );
        assert_eq!(ide_server_net::kept(&store, "kiri"), Some(held));
        assert_eq!(store.get(&format!("{ADDRESSES}kiri")).unwrap(), before);
    }

    #[test]
    fn a_mac_with_a_shared_key_is_registered_anew_by_a_pair_and_its_old_device_goes() {
        let dir = ide_core::testing::Scratch::new("direct-shared");
        let (endpoint, _hub) = serving(dir.path());
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        let store = ide_secrets::Memory::default();
        let (old, _) = ide_server_net::paired_over(&client, "Mac").unwrap();
        let shared = serde_json::json!({
            "device": old.device,
            "key": "00".repeat(32),
            "fingerprint": old.fingerprint.to_hex(),
        });
        ide_server_net::keep(&store, "kiri", &serde_json::from_value(shared).unwrap()).unwrap();
        pair(&client, "kiri", "kiri", &store).unwrap();
        let kept = ide_server_net::kept(&store, "kiri").unwrap();
        assert_ne!(kept.device, old.device);
        let Ok(Reply::Devices(list)) = client.call(Call::Devices, ASK) else {
            panic!("no devices")
        };
        let ids: Vec<_> = list.devices.iter().map(|device| device.id.as_str()).collect();
        assert_eq!(ids, [kept.device.as_str()]);
    }

    #[test]
    fn a_mac_that_pairs_twice_at_once_leaves_the_device_it_keeps_alone() {
        let dir = ide_core::testing::Scratch::new("direct-twice");
        let (endpoint, _hub) = serving(dir.path());
        let store = ide_secrets::Memory::default();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
                    start.wait();
                    pair(&client, "kiri", "kiri", &store).unwrap();
                });
            }
        });
        let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
        let Ok(Reply::Devices(list)) = client.call(Call::Devices, ASK) else {
            panic!("no devices")
        };
        let ids: Vec<_> = list.devices.iter().map(|device| device.id.as_str()).collect();
        let kept = ide_server_net::kept(&store, "kiri").unwrap();
        assert_eq!(ids, [kept.device.as_str()]);
    }

    #[test]
    fn an_ipv6_host_is_bracketed_and_a_listed_name_is_not_added_twice() {
        assert_eq!(addresses_of(&[], "fd7a::1", 7341), vec!["[fd7a::1]:7341".to_string()]);
        let listening = vec![
            "kiri:7341".to_string(),
            "[::1]:7341".to_string(),
            "[fd7a::2]:7341".to_string(),
        ];
        assert_eq!(
            addresses_of(&listening, "kiri", 7341),
            vec!["[fd7a::2]:7341".to_string(), "kiri:7341".to_string()],
            "a name that is no socket address is not the server's own, and the loopback stays out"
        );
        assert_eq!(
            addresses_of(&["100.1.2.3:7341".to_string()], "100.1.2.3", 7341),
            vec!["100.1.2.3:7341".to_string()]
        );
    }

    #[test]
    fn an_address_nobody_listens_at_or_that_is_none_does_not_answer() {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        assert!(!answers(&format!("127.0.0.1:{port}")));
        assert!(!answers("not an address"));
        let listening = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(answers(&listening.local_addr().unwrap().to_string()));
    }

    #[test]
    fn this_mac_has_a_host_name_without_its_local_domain() {
        let name = host_name().unwrap();
        assert!(!name.is_empty() && !name.ends_with(".local"));
    }

    #[test]
    fn nothing_kept_or_something_unreadable_is_no_address() {
        let store = ide_secrets::Memory::default();
        assert!(kept_addresses(&store, "dev@kiri").is_empty());
        store.set(&format!("{ADDRESSES}dev@kiri"), "not json").unwrap();
        assert!(kept_addresses(&store, "dev@kiri").is_empty());
    }

    #[test]
    fn a_paired_machine_whose_addresses_do_not_answer_is_reached_through_the_bridge() {
        let dir = ide_core::testing::Scratch::new("direct-bridge");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = free.local_addr().unwrap().to_string();
        drop(free);
        let store: Arc<dyn SecretStore> = Arc::new(ide_secrets::Memory::default());
        keep(store.as_ref(), "dev@kiri", &credentials(), vec![gone]);
        let reached = reach(&forward(Some("dev"), "kiri"), Some(&store), &|| endpoint.connect());
        let (_client, route) = reached.unwrap_or_else(|_| panic!("the bridge reaches the server"));
        assert_eq!(route, Route::Bridge);
    }

    #[test]
    fn a_machine_without_a_server_is_not_reached() {
        let bridge = || Err(std::io::Error::other("no ide-server there"));
        assert!(reach(&forward(None, "kiri"), None, &bridge).is_err());
    }

    #[test]
    fn kept_addresses_come_back() {
        let store = ide_secrets::Memory::default();
        let credentials: Credentials = serde_json::from_value(serde_json::json!({
            "device": "d",
            "key": "00".repeat(32),
            "fingerprint": "00".repeat(32),
        }))
        .unwrap_or_else(|_| panic!("credentials parse"));
        keep(&store, "dev@kiri", &credentials, vec!["kiri:7341".into()]);
        assert_eq!(kept_addresses(&store, "dev@kiri"), vec!["kiri:7341".to_string()]);
        assert!(ide_server_net::kept(&store, "dev@kiri").is_some());
    }
}
