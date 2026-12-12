//! The way to a remote machine's server in the order the owner set (docs/phase-22.md, E292): directly over the
//! network (Tailscale, an ssh tunnel) with the device key paired earlier, else the ssh bridge, which then pairs this
//! Mac so the next connection goes directly.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use ide_remote::Forward;
use ide_secrets::SecretStore;
use ide_server::Client;
use ide_server::net::{Credentials, Reached, Route};
use ide_wire::{Call, ClientKind, Reply};
use serde::{Deserialize, Serialize};

/// How long an address may take to accept a TCP connection before the next way is tried; the main thread waits.
const KNOCK: Duration = Duration::from_millis(600);
/// How long the server there may take to say where it listens.
const ASK: Duration = Duration::from_secs(5);
/// The prefix of the keychain account with the addresses; the credentials are under `ide_server::net::keep`'s.
const ADDRESSES: &str = "server-network-addresses:";

/// What the app keeps of a machine besides its credentials: where its server listened when last asked.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Addresses(Vec<String>);

/// The server of the machine `forward` leads to, reached directly where it was paired, else through `bridge`.
pub(super) fn reach(
    forward: &Forward,
    store: Option<&Arc<dyn SecretStore>>,
    bridge: &dyn Fn() -> std::io::Result<std::os::unix::net::UnixStream>,
) -> Option<(Client, Route)> {
    let server = server_name(forward);
    let credentials = store.and_then(|store| ide_server::net::kept(store.as_ref(), &server));
    let addresses: Vec<String> = match (&credentials, store) {
        (Some(_), Some(store)) => kept_addresses(store.as_ref(), &server)
            .into_iter()
            .filter(|address| answers(address))
            .collect(),
        _ => Vec::new(),
    };
    match ide_server::net::reach(
        &addresses,
        credentials.as_ref(),
        Some(bridge),
        ClientKind::Bridge,
        ide_product::VERSION,
    ) {
        Reached::Connected { client, route } => Some((client, route)),
        Reached::Unreachable(why) => {
            ide_core::diag::report("remote server", format!("{server}: {why}"));
            None
        }
    }
}

/// Pairs this Mac through `client`, a bridge the server trusts, and keeps the credentials and the server's network
/// addresses, so the next connection goes directly; off the main thread, since the server may take a moment.
pub(super) fn pair_for_later(client: Arc<Client>, forward: &Forward, store: Arc<dyn SecretStore>) {
    let server = server_name(forward);
    let host = forward.target.host.clone();
    let spawned = ide_ui_common::util::spawn("remote-pair", move || {
        let name = host_name().unwrap_or_else(|| "Mac".into());
        let (credentials, port) = match ide_server::net::paired_over(&client, &name) {
            Ok(paired) => paired,
            Err(error) => {
                ide_core::diag::report("remote server", format!("{server}: not paired: {error}"));
                return;
            }
        };
        let listening = match client.call(Call::Network, ASK) {
            Ok(Reply::Network(state)) => state.listening,
            _ => Vec::new(),
        };
        keep(
            store.as_ref(),
            &server,
            &credentials,
            addresses_of(&listening, &host, port),
        );
    });
    if let Err(error) = spawned {
        ide_core::diag::report("remote server", format!("cannot pair: {}", error.0));
    }
}

fn keep(store: &dyn SecretStore, server: &str, credentials: &Credentials, addresses: Vec<String>) {
    if let Err(error) = ide_server::net::keep(store, server, credentials) {
        ide_core::diag::report("remote server", format!("{server}: cannot keep the key: {error:?}"));
        return;
    }
    let text = serde_json::to_string(&Addresses(addresses)).unwrap_or_default();
    if let Err(error) = store.set(&format!("{ADDRESSES}{server}"), &text) {
        ide_core::diag::report(
            "remote server",
            format!("{server}: cannot keep the addresses: {error:?}"),
        );
    }
}

fn kept_addresses(store: &dyn SecretStore, server: &str) -> Vec<String> {
    store
        .get(&format!("{ADDRESSES}{server}"))
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Addresses>(&text).ok())
        .map(|kept| kept.0)
        .unwrap_or_default()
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
    let mut name = [0u8; 256];
    // SAFETY: `name` is writable for its whole length, which the call gets.
    let failed = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0;
    if failed {
        return None;
    }
    let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
    let name = String::from_utf8_lossy(&name[..end]);
    Some(name.trim_end_matches(".local").to_string()).filter(|name| !name.is_empty())
}

/// The machine as the keychain names it: its user and host.
fn server_name(forward: &Forward) -> String {
    let target = &forward.target;
    match &target.user {
        Some(user) => format!("{user}@{}", target.host),
        None => target.host.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_keychain_names_a_machine_by_its_user_and_host() {
        assert_eq!(server_name(&forward(Some("dev"), "kiri")), "dev@kiri");
        assert_eq!(server_name(&forward(None, "kiri")), "kiri");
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
        let (_client, route) = reached.unwrap_or_else(|| panic!("the bridge reaches the server"));
        assert_eq!(route, Route::Bridge);
    }

    #[test]
    fn a_machine_without_a_server_is_not_reached() {
        let bridge = || Err(std::io::Error::other("no ide-server there"));
        assert!(reach(&forward(None, "kiri"), None, &bridge).is_none());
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
        assert!(ide_server::net::kept(&store, "dev@kiri").is_some());
    }
}
