//! The devices of iPhones that a Mac connected to this server asks for, so they reach the server directly without a
//! pairing code (E304); `ide-server grant` and the Mac app's own server both make them here. Each is registered by the
//! public key the iPhone left ([`enroll`]), so no key is handed on (docs/phase-32.md, E466).

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use ide_companion::GRANT_DEVICE;
use ide_wire::{Allowance, Call, DeviceInfo, DeviceKind, Listen, NetworkSettings, Reply, RevokedDevice, refusal};
use serde::{Deserialize, Serialize};

use ide_server_client::{CallError, Client};

use crate::PublicKey;

const ASK: Duration = Duration::from_secs(5);
/// How long the resolver has for the machine's name in the tailnet.
const NAMING: Duration = Duration::from_secs(3);

/// Why the server made no device for the iPhone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantError {
    /// A call got no answer.
    Call(CallError),
    /// The server refused, with its reason.
    Refused(String),
    /// The server answered with something other than what was asked for.
    Unexpected,
}

impl std::fmt::Display for GrantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GrantError::Call(error) => error.fmt(f),
            GrantError::Refused(reason) => f.write_str(reason),
            GrantError::Unexpected => f.write_str("unexpected answer"),
        }
    }
}

impl std::error::Error for GrantError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GrantError::Call(error) => Some(error),
            GrantError::Refused(_) | GrantError::Unexpected => None,
        }
    }
}

/// The public keys of iPhones a Mac asks devices for, as `ide-server grant` reads them from its standard input.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enroll {
    pub enroll: Vec<String>,
    /// Those of iPhones that were refused as the device they shared, which get one only while the server still has that
    /// device: otherwise the user revoked it, and with it them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<Again>,
    /// Those of iPhones the server had registered before, which get access again only while it still lists one of their
    /// devices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lapsed: Vec<Lapsed>,
    /// What the Mac knows of the iPhones it asks for, or only asks about: none whose device the user revoked after
    /// letting it in gets access.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<Allowed>,
}

/// See [`Enroll::lapsed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lapsed {
    /// The device one of the iPhone's keys was registered as.
    pub device: String,
    /// The public key the iPhone gets access with now.
    pub public: String,
}

/// See [`Enroll::allowed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    pub public: String,
    /// The devices the iPhone has or had, which only count against it.
    pub devices: Vec<String>,
    /// When the user let it in, 0 where nobody was asked.
    pub at_ms: u64,
}

/// See [`Enroll::again`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Again {
    pub shared: String,
    pub enroll: Vec<String>,
}

/// Where iPhones reach a server, and what came of [`Enroll`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reachable {
    pub addresses: Vec<String>,
    pub fingerprint: String,
    /// The public keys that have a device now.
    pub enrolled: Vec<String>,
    /// The devices of [`Enroll::lapsed`] that had lapsed; an older `ide-server` names none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lapsed: Vec<String>,
    /// The public keys asked for or about whose device the user revoked; an older `ide-server` names none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revoked: Vec<String>,
}

/// Registers the iPhones `wanted` names at the server at `client` and says where they reach it; `None`, with none
/// registered, when they could not, since the server listens only on the loopback there or not at all.
pub fn enroll(client: &Client, wanted: &Enroll) -> Result<Option<Reachable>, GrantError> {
    enroll_at(
        client,
        wanted,
        &Machine {
            listening: &ide_wire::listen_addresses,
            name: &tailnet_name,
        },
    )
}

/// What a machine's network gives the server on it.
pub struct Machine<'a> {
    /// The addresses it listens at, with or without those of the local network.
    pub listening: &'a dyn Fn(bool) -> Vec<IpAddr>,
    /// The name one of its tailnet addresses goes by.
    pub name: &'a dyn Fn(&[IpAddr]) -> Option<String>,
}

/// [`enroll`] at a server on `machine`.
pub fn enroll_at(client: &Client, wanted: &Enroll, machine: &Machine) -> Result<Option<Reachable>, GrantError> {
    let Reply::Network(state) = ask(client, Call::Network)? else {
        return Err(GrantError::Unexpected);
    };
    if state.settings.listen == Listen::Off {
        return Ok(None);
    }
    let addresses = dialled(machine, &state.settings);
    if addresses.is_empty() {
        return Ok(None);
    }
    let devices = if wanted.again.is_some() || !wanted.lapsed.is_empty() {
        let Reply::Devices(list) = ask(client, Call::Devices)? else {
            return Err(GrantError::Unexpected);
        };
        list.devices
    } else {
        Vec::new()
    };
    let (publics, mut revoked) = wanted.sorted(&devices, &state.revoked);
    let lapsed: Vec<&Lapsed> = (wanted.lapsed.iter())
        .filter(|asked| (devices.iter()).any(|device| device.lapsed && device.id == asked.device))
        .collect();
    let mut enrolled = Vec::new();
    for public in publics {
        let replaces = lapsed.iter().filter(|asked| asked.public == public);
        let call = Call::EnrollDevice {
            name: GRANT_DEVICE.to_string(),
            public: public.clone(),
            kind: DeviceKind::Phone,
            replaces: replaces.map(|asked| asked.device.clone()).collect(),
            allowed: Some(wanted.allowance(&public)),
        };
        match client.call(call, ASK) {
            Ok(Reply::Enrolled(_)) => enrolled.push(public),
            // The user took its access since the server listed whom it revoked.
            Err(CallError::Refused(why)) if why.is(refusal::REVOKED) => revoked.push(public),
            Ok(_) => return Err(GrantError::Unexpected),
            Err(error) => return Err(GrantError::Call(error)),
        }
    }
    let lapsed = (lapsed.into_iter())
        .filter(|asked| enrolled.contains(&asked.public))
        .map(|asked| asked.device.clone())
        .collect();
    Ok(Some(Reachable {
        addresses,
        fingerprint: state.fingerprint,
        enrolled,
        lapsed,
        revoked,
    }))
}

impl Enroll {
    /// What the server is told of the user's word for the iPhone with the key `public`.
    fn allowance(&self, public: &str) -> Allowance {
        let allowed = self.allowed.iter().find(|allowed| allowed.public == public);
        let shared = (self.again.iter())
            .filter(|again| again.enroll.iter().any(|key| key == public))
            .map(|again| &again.shared);
        let lapsed = (self.lapsed.iter())
            .filter(|asked| asked.public == public)
            .map(|asked| &asked.device);
        let mut devices = allowed.map(|allowed| allowed.devices.clone()).unwrap_or_default();
        for device in shared.chain(lapsed) {
            if !devices.contains(device) {
                devices.push(device.clone());
            }
        }
        Allowance {
            at_ms: allowed.map_or(0, |allowed| allowed.at_ms),
            devices,
        }
    }

    /// The public keys that get access at a server that lists `devices`, and those asked for or about that do not since
    /// the user `revoked` a device of theirs.
    fn sorted(&self, devices: &[DeviceInfo], revoked: &[RevokedDevice]) -> (Vec<String>, Vec<String>) {
        let is_listed = |id: &String| devices.iter().any(|device| device.id == *id);
        let again = (self.again.iter()).filter(|again| is_listed(&again.shared));
        let back = (self.lapsed.iter()).filter(|asked| is_listed(&asked.device));
        let mut publics: Vec<String> = Vec::new();
        for public in (self.enroll.iter())
            .chain(again.flat_map(|again| &again.enroll))
            .chain(back.map(|asked| &asked.public))
        {
            if !publics.contains(public) {
                publics.push(public.clone());
            }
        }
        let is_revoked = |public: &String| {
            let own = PublicKey::from_text(public).map(|public| public.device_id());
            let allowed = self.allowed.iter().find(|allowed| allowed.public == *public);
            (revoked.iter())
                .filter(|revoked| allowed.is_none_or(|allowed| allowed.at_ms <= revoked.revoked_ms))
                .any(|revoked| {
                    own.as_ref() == Some(&revoked.id)
                        || allowed.is_some_and(|allowed| allowed.devices.contains(&revoked.id))
                })
        };
        let mut gone: Vec<String> = (self.allowed.iter())
            .map(|allowed| allowed.public.clone())
            .filter(&is_revoked)
            .collect();
        publics.retain(|public| {
            let stays = !is_revoked(public);
            if !stays && !gone.contains(public) {
                gone.push(public.clone());
            }
            stays
        });
        (publics, gone)
    }
}

/// Where the iPhone dials a server with `settings` on `machine`, in the order it tries them (E500): by the machine's
/// name in the tailnet, at its tailnet addresses, then in the local network where the server listens there.
fn dialled(machine: &Machine, settings: &NetworkSettings) -> Vec<String> {
    let listening = (machine.listening)(settings.local_network);
    let (tailnet, others): (Vec<IpAddr>, Vec<IpAddr>) =
        (listening.into_iter()).partition(|address| ide_wire::is_tailnet(*address));
    let name = (!tailnet.is_empty()).then(|| (machine.name)(&tailnet)).flatten();
    let private = (others.into_iter()).filter(|address| settings.local_network && ide_wire::is_private(*address));
    let port = settings.port;
    (name.filter(|name| ide_companion::is_tailnet_name(name)))
        .map(|name| format!("{name}:{port}"))
        .into_iter()
        .chain((tailnet.iter().copied().chain(private)).map(|address| SocketAddr::new(address, port).to_string()))
        .collect()
}

/// The name the resolver, which in a tailnet is Tailscale's, gives one of `addresses`; `None` where it does not within
/// [`NAMING`]. Its own command is no help: the app for the Mac installs none by itself.
fn tailnet_name(addresses: &[IpAddr]) -> Option<String> {
    let (named, names) = std::sync::mpsc::channel();
    for address in addresses.iter().copied() {
        let named = named.clone();
        let asked = std::thread::Builder::new().name("tailnet-name".into()).spawn(move || {
            if let Some(name) = ide_wire::host_name(address).filter(|name| ide_companion::is_tailnet_name(name)) {
                let _ = named.send(name);
            }
        });
        if let Err(error) = asked {
            ide_core::diag::report("server", format!("cannot look up the tailnet name: {error}"));
        }
    }
    drop(named);
    names.recv_timeout(NAMING).ok()
}

fn ask(client: &Client, call: Call) -> Result<Reply, GrantError> {
    match client.call(call, ASK) {
        Ok(Reply::Refused(why)) => Err(GrantError::Refused(why.reason)),
        Ok(reply) => Ok(reply),
        Err(error) => Err(GrantError::Call(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::os::unix::net::UnixStream;

    use ide_wire::{ClientKind, NetworkState};

    use super::*;

    fn state(listen: Listen) -> NetworkState {
        NetworkState {
            settings: NetworkSettings {
                listen,
                port: 7341,
                local_network: false,
            },
            listening: Vec::new(),
            fingerprint: "ff".into(),
            pairing: None,
            revoked: Vec::new(),
        }
    }

    /// What came of `wanted` at a server that answers with `replies` in turn and hangs up after them, and the calls it
    /// heard.
    fn asked(wanted: &Enroll, replies: Vec<Reply>) -> (Result<Option<Reachable>, GrantError>, Vec<Call>) {
        asked_at(wanted, replies, &ide_wire::listen_addresses(false))
    }

    /// [`asked`] on a machine with the addresses `listening`.
    fn asked_at(
        wanted: &Enroll,
        replies: Vec<Reply>,
        listening: &[IpAddr],
    ) -> (Result<Option<Reachable>, GrantError>, Vec<Call>) {
        let (near, far) = UnixStream::pair().unwrap();
        let ended = far.try_clone().unwrap();
        let mut replies = replies.into_iter();
        let heard = ide_wire::testing::scripted(far, move |_| {
            let reply = replies.next();
            if reply.is_none() {
                let _ = ended.shutdown(std::net::Shutdown::Both);
            }
            reply
        })
        .unwrap();
        let client = Client::over(near, ClientKind::Mac, "1").unwrap();
        let machine = Machine {
            listening: &|_| listening.to_vec(),
            name: &|_| None,
        };
        let made = enroll_at(&client, wanted, &machine);
        drop(client);
        (made, heard.iter().collect())
    }

    #[test]
    fn a_server_with_its_network_off_makes_no_device() {
        let (made, heard) = asked(&Enroll::default(), vec![Reply::Network(state(Listen::Off))]);
        assert_eq!(made, Ok(None), "the iPhone could not reach it");
        assert_eq!(heard, [Call::Network]);
    }

    fn enrolled() -> Reply {
        Reply::Enrolled(ide_wire::EnrolledDevice {
            device: "d".into(),
            fingerprint: "ff".into(),
            port: 7341,
        })
    }

    /// What came of `wanted` with the server's `replies` after its state, and the calls it heard after that; `None` on
    /// a machine in no tailnet.
    fn enrolling(wanted: &Enroll, replies: Vec<Reply>) -> Option<(Reachable, Vec<Call>)> {
        enrolling_where(wanted, Vec::new(), replies)
    }

    /// [`enrolling`] at a server whose user `revoked` some devices.
    fn enrolling_where(
        wanted: &Enroll,
        revoked: Vec<RevokedDevice>,
        replies: Vec<Reply>,
    ) -> Option<(Reachable, Vec<Call>)> {
        let state = Reply::Network(NetworkState {
            revoked,
            ..state(Listen::Automatic)
        });
        let (made, mut heard) = asked(wanted, std::iter::once(state).chain(replies).collect());
        let made = made.unwrap();
        assert_eq!(heard.remove(0), Call::Network);
        let addresses: Vec<String> = (ide_wire::listen_addresses(false).into_iter())
            .filter(|address| ide_wire::is_tailnet(*address))
            .map(|address| SocketAddr::new(address, 7341).to_string())
            .collect();
        assert_eq!(made.is_none(), addresses.is_empty());
        let made = made?;
        assert_eq!((&made.addresses, made.fingerprint.as_str()), (&addresses, "ff"));
        Some((made, heard))
    }

    /// The call for the key `public` of an iPhone that had `devices`.
    fn enrolling_call(public: &str, devices: &[&str]) -> Call {
        Call::EnrollDevice {
            name: GRANT_DEVICE.into(),
            public: public.into(),
            kind: DeviceKind::Phone,
            replaces: Vec::new(),
            allowed: Some(Allowance {
                at_ms: 0,
                devices: devices.iter().map(|device| (*device).to_owned()).collect(),
            }),
        }
    }

    #[test]
    fn iphones_with_keys_are_registered_by_them_and_no_key_comes_back() {
        let wanted = Enroll {
            enroll: vec!["k1".into(), "k2".into()],
            ..Enroll::default()
        };
        let Some((made, heard)) = enrolling(&wanted, vec![enrolled(), enrolled()]) else {
            return;
        };
        assert_eq!(made.enrolled, ["k1", "k2"]);
        assert_eq!(heard, [enrolling_call("k1", &[]), enrolling_call("k2", &[])]);
    }

    fn of_devices(devices: Vec<DeviceInfo>) -> Reply {
        Reply::Devices(ide_wire::DeviceList { revision: 1, devices })
    }

    fn listed(id: &str, lapsed: bool) -> ide_wire::DeviceInfo {
        ide_wire::DeviceInfo {
            id: id.into(),
            name: GRANT_DEVICE.into(),
            paired_ms: 1,
            seen_ms: None,
            lapsed,
        }
    }

    #[test]
    fn an_iphone_the_server_still_lists_gets_back_in_and_takes_its_lapsed_place() {
        let asked = |device: &str, public: &str| Lapsed {
            device: device.into(),
            public: public.into(),
        };
        let wanted = Enroll {
            lapsed: vec![
                asked("old", "moved"),
                asked("older", "moved"),
                asked("in", "i"),
                asked("unknown", "u"),
            ],
            ..Enroll::default()
        };
        let devices = vec![listed("old", true), listed("in", false)];
        let replies = vec![of_devices(devices), enrolled(), enrolled()];
        let Some((made, heard)) = enrolling(&wanted, replies) else {
            return;
        };
        assert_eq!(made.enrolled, ["moved", "i"]);
        assert_eq!(made.lapsed, ["old"]);
        assert!(made.revoked.is_empty(), "nobody knows why it does not know that one");
        let moved = Call::EnrollDevice {
            name: GRANT_DEVICE.into(),
            public: "moved".into(),
            kind: DeviceKind::Phone,
            replaces: vec!["old".into()],
            allowed: Some(Allowance {
                at_ms: 0,
                devices: vec!["old".into(), "older".into()],
            }),
        };
        assert_eq!(heard, [Call::Devices, moved, enrolling_call("i", &["in"])]);
    }

    #[test]
    fn a_revoked_iphone_gets_access_by_no_key_until_the_user_lets_it_in_anew() {
        let key = || crate::KeyPair::new().unwrap().public();
        let (known, renewed) = (key(), key());
        let revoked = vec![RevokedDevice {
            id: known.device_id(),
            revoked_ms: 100_000,
        }];
        let allowed = |public: &PublicKey, devices: Vec<String>, at_ms: u64| Allowed {
            public: public.to_text(),
            devices,
            at_ms,
        };
        let enroll = |public: &PublicKey, allowed: Vec<Allowed>| Enroll {
            enroll: vec![public.to_text()],
            allowed,
            ..Enroll::default()
        };
        let by_old = vec![known.device_id()];
        for wanted in [
            enroll(&known, Vec::new()),
            enroll(&known, vec![allowed(&known, Vec::new(), 100_000)]),
            enroll(&renewed, vec![allowed(&renewed, by_old.clone(), 99_999)]),
            Enroll {
                allowed: vec![allowed(&renewed, by_old.clone(), 0)],
                ..Enroll::default()
            },
        ] {
            let Some((made, heard)) = enrolling_where(&wanted, revoked.clone(), Vec::new()) else {
                return;
            };
            assert!(made.enrolled.is_empty() && heard.is_empty());
            assert_eq!(made.revoked.len(), 1, "{wanted:?}");
        }
        let anew = enroll(&renewed, vec![allowed(&renewed, by_old, 100_001)]);
        let (made, _) = enrolling_where(&anew, revoked, vec![enrolled()]).unwrap();
        assert_eq!(made.enrolled, [renewed.to_text()]);
        assert!(made.revoked.is_empty());
    }

    #[test]
    fn an_iphone_revoked_after_the_look_counts_as_revoked_and_the_others_still_get_access() {
        let wanted = Enroll {
            enroll: vec!["k1".into(), "k2".into()],
            ..Enroll::default()
        };
        let replies = vec![
            Reply::Network(state(Listen::Automatic)),
            Reply::refused_as(refusal::REVOKED, "revoked"),
            enrolled(),
        ];
        let tailnet = [IpAddr::V4(Ipv4Addr::new(100, 121, 223, 42))];
        let made = asked_at(&wanted, replies, &tailnet).0.unwrap().unwrap();
        assert_eq!(made.enrolled, ["k2"]);
        assert_eq!(made.revoked, ["k1"]);
    }

    #[test]
    fn an_iphone_that_shared_a_device_gets_its_own_only_while_that_was_not_revoked() {
        let wanted = Enroll {
            enroll: Vec::new(),
            again: Some(Again {
                shared: "d-1".into(),
                enroll: vec!["k".into()],
            }),
            ..Enroll::default()
        };
        let device = |id: &str| listed(id, false);
        let revoked = enrolling(&wanted, vec![of_devices(vec![device("d-2")])]);
        let moved = enrolling(&wanted, vec![of_devices(vec![device("d-1")]), enrolled()]);
        let (Some((revoked, asked)), Some((moved, heard))) = (revoked, moved) else {
            return;
        };
        assert!(revoked.enrolled.is_empty());
        assert_eq!(asked, [Call::Devices]);
        assert_eq!(moved.enrolled, ["k"]);
        assert_eq!(heard, [Call::Devices, enrolling_call("k", &["d-1"])]);
    }

    #[test]
    fn what_a_mac_wants_reads_as_it_is_written() {
        let read = |text| serde_json::from_str::<Enroll>(text).unwrap();
        let mut enroll = Enroll {
            enroll: vec!["k".into()],
            ..Enroll::default()
        };
        assert_eq!(read(r#"{"enroll":["k"]}"#), enroll.clone());
        enroll.again = Some(Again {
            shared: "d".into(),
            enroll: Vec::new(),
        });
        enroll.lapsed.push(Lapsed {
            device: "e".into(),
            public: "k".into(),
        });
        enroll.allowed.push(Allowed {
            public: "k".into(),
            devices: vec!["e".into()],
            at_ms: 7,
        });
        let text = serde_json::to_string(&enroll).unwrap();
        assert_eq!(read(&text), enroll);
    }

    #[test]
    fn the_iphone_and_the_server_agree_on_the_tailnet_and_private_networks() {
        for address in [
            "100.63.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "100.128.0.0",
            "fd7a:115c:a1e0::1",
            "fd7a:115c:a1e1::1",
            "::1",
            "10.0.0.1",
            "172.15.0.1",
            "172.16.0.1",
            "192.168.1.2",
            "fc00::1",
            "fd12::1",
        ] {
            let address: IpAddr = address.parse().unwrap();
            assert_eq!(
                ide_companion::is_tailnet(address),
                ide_wire::is_tailnet(address),
                "{address}"
            );
            assert_eq!(
                ide_companion::is_private(address),
                ide_wire::is_private(address),
                "{address}"
            );
        }
    }

    #[test]
    fn a_refusal_a_lost_connection_or_a_wrong_answer_makes_no_device() {
        let made = |replies| asked(&Enroll::default(), replies).0;
        let refused = Err(GrantError::Call(CallError::Refused("not here".into())));
        assert_eq!(made(vec![Reply::refused("not here")]), refused);
        assert_eq!(made(Vec::new()), Err(GrantError::Call(CallError::Closed)));
        let devices = of_devices(Vec::new());
        assert_eq!(
            made(vec![devices]),
            Err(GrantError::Call(CallError::Expired)),
            "unreadable"
        );
    }

    #[test]
    fn why_no_device_was_made_reads_as_a_sentence_and_keeps_the_calls_error() {
        use std::error::Error as _;
        let lost = GrantError::Call(CallError::Closed);
        assert_eq!(lost.to_string(), CallError::Closed.to_string());
        assert_eq!(
            lost.source().map(ToString::to_string),
            Some(CallError::Closed.to_string())
        );
        let refused = GrantError::Refused("network access is off".into());
        assert_eq!(refused.to_string(), "network access is off");
        assert!(refused.source().is_none());
        assert_eq!(GrantError::Unexpected.to_string(), "unexpected answer");
        assert!(GrantError::Unexpected.source().is_none());
    }

    #[test]
    fn the_iphone_gets_the_tailnet_name_first_and_private_addresses_only_where_the_server_listens_there() {
        let addresses = |_| {
            vec![
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2)),
                IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5)),
                IpAddr::V4(Ipv4Addr::new(100, 121, 223, 42)),
                IpAddr::V6(Ipv6Addr::new(0xfd7a, 0x115c, 0xa1e0, 0, 0, 0, 0, 1)),
            ]
        };
        let handed = |name: &'static str, local_network| {
            let machine = Machine {
                listening: &addresses,
                name: &|_| Some(name.to_owned()),
            };
            let settings = NetworkSettings {
                listen: Listen::Automatic,
                port: 7341,
                local_network,
            };
            dialled(&machine, &settings)
        };
        let tailnet = ["100.121.223.42:7341", "[fd7a:115c:a1e0::1]:7341"];
        let named = ["mac.tail1234.ts.net:7341"].iter().chain(&tailnet);
        assert_eq!(
            handed("mac.tail1234.ts.net", false),
            named.clone().copied().collect::<Vec<_>>()
        );
        assert_eq!(
            handed("mac.tail1234.ts.net", true),
            named.chain(&["192.168.1.2:7341"]).copied().collect::<Vec<_>>()
        );
        assert_eq!(handed("mac.example.com", false), tailnet, "no name of another network");
    }

    #[test]
    fn a_machine_in_no_tailnet_is_not_asked_for_its_name() {
        let machine = Machine {
            listening: &|_| vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2))],
            name: &|_| panic!("no tailnet"),
        };
        let settings = NetworkSettings {
            listen: Listen::Automatic,
            port: 7341,
            local_network: true,
        };
        assert_eq!(dialled(&machine, &settings), ["192.168.1.2:7341"]);
    }
}
