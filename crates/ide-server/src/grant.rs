//! A device for the iPhone that a Mac connected to this server asks for, so the iPhone reaches the server directly
//! without a pairing code (E304); `ide-server grant` and the Mac app's own server both make it here.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use ide_companion::{GRANT_DEVICE, Grant, GrantKey};
use ide_wire::{Call, Listen, NetworkState, Reply};

use crate::{CallError, Client};

const ASK: Duration = Duration::from_secs(5);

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

/// A new device for the iPhone on the server at `client`, which the iPhone knows as `name`; `None` when the iPhone
/// already holds one for this server (`granted` lists the fingerprints of those) or could not reach it, since the
/// server listens only on the loopback here or not at all.
pub fn grant(client: &Client, name: &str, granted: &[String]) -> Result<Option<Grant>, GrantError> {
    let Reply::Network(state) = ask(client, Call::Network)? else {
        return Err(GrantError::Unexpected);
    };
    let addresses = tailnet(&ide_wire::listen_addresses(), state.settings.port);
    if !wanted(&state, &addresses, granted) {
        return Ok(None);
    }
    let call = Call::PairDevice {
        name: GRANT_DEVICE.to_string(),
    };
    let Reply::Paired(credentials) = ask(client, call)? else {
        return Err(GrantError::Unexpected);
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

fn ask(client: &Client, call: Call) -> Result<Reply, GrantError> {
    match client.call(call, ASK) {
        Ok(Reply::Refused { reason }) => Err(GrantError::Refused(reason)),
        Ok(reply) => Ok(reply),
        Err(error) => Err(GrantError::Call(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Write as _};
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::os::unix::net::UnixStream;
    use std::thread::JoinHandle;

    use ide_process::framing;
    use ide_wire::{ClientKind, DeviceCredentials, Message, NetworkSettings, PROTOCOL, Welcome};

    use super::*;

    fn state(listen: Listen) -> NetworkState {
        NetworkState {
            settings: NetworkSettings { listen, port: 7341 },
            listening: Vec::new(),
            fingerprint: "ff".into(),
            pairing: None,
        }
    }

    /// A client of a server that welcomes it, answers its calls with `replies` in turn and then hangs up; the server
    /// hands back the calls it heard once the client is gone.
    fn scripted(replies: Vec<Reply>) -> (Client, JoinHandle<Vec<Call>>) {
        let (near, far) = UnixStream::pair().unwrap();
        let server = std::thread::spawn(move || {
            let mut reader = BufReader::new(far.try_clone().unwrap());
            let mut writer = far;
            let mut replies = replies.into_iter();
            let mut heard = Vec::new();
            while let Ok(Some(body)) = framing::read(&mut reader) {
                let Ok(Message::Call { id, call }) = Message::from_body(&body) else {
                    continue;
                };
                let reply = match call {
                    Call::Hello(_) => Reply::Welcome(Welcome {
                        instance: "scripted".into(),
                        version: "9.9.9".into(),
                        protocol: PROTOCOL,
                    }),
                    call => {
                        heard.push(call);
                        let Some(reply) = replies.next() else { break };
                        reply
                    }
                };
                if writer.write_all(&Message::Reply { id, reply }.to_frame()).is_err() {
                    break;
                }
            }
            heard
        });
        (Client::over(near, ClientKind::Mac, "1").unwrap(), server)
    }

    /// What `grant` made with the server's `replies` and the iPhone's `granted` devices, and the calls it made.
    fn granted(replies: Vec<Reply>, granted: &[String]) -> (Result<Option<Grant>, GrantError>, Vec<Call>) {
        let (client, server) = scripted(replies);
        let made = grant(&client, "Build box", granted);
        drop(client);
        (made, server.join().unwrap())
    }

    fn credentials() -> DeviceCredentials {
        DeviceCredentials {
            device: "d-1".into(),
            key: "00ff".into(),
            fingerprint: "ff".into(),
            port: 7341,
        }
    }

    #[test]
    fn a_server_with_its_network_off_makes_no_device() {
        let (made, heard) = granted(vec![Reply::Network(state(Listen::Off))], &[]);
        assert_eq!(made, Ok(None));
        assert_eq!(heard, [Call::Network]);
    }

    #[test]
    fn a_server_the_iphone_holds_a_device_for_makes_no_second_one() {
        let (made, heard) = granted(vec![Reply::Network(state(Listen::Automatic))], &["ff".into()]);
        assert_eq!(made, Ok(None));
        assert_eq!(heard, [Call::Network]);
    }

    #[test]
    fn a_server_in_the_tailnet_makes_the_iphone_a_device_under_the_name_it_knows_the_server_by() {
        let replies = vec![Reply::Network(state(Listen::Automatic)), Reply::Paired(credentials())];
        let (made, heard) = granted(replies, &[]);
        let addresses = tailnet(&ide_wire::listen_addresses(), 7341);
        if addresses.is_empty() {
            assert_eq!(made, Ok(None), "this machine is in no tailnet");
            assert_eq!(heard, [Call::Network]);
            return;
        }
        let expected = Grant {
            name: "Build box".into(),
            addresses,
            credentials: GrantKey {
                device: "d-1".into(),
                key: "00ff".into(),
                fingerprint: "ff".into(),
            },
        };
        assert_eq!(made, Ok(Some(expected)));
        assert_eq!(
            heard,
            [
                Call::Network,
                Call::PairDevice {
                    name: GRANT_DEVICE.into()
                }
            ]
        );
    }

    #[test]
    fn a_refusal_a_lost_connection_or_a_wrong_answer_makes_no_device() {
        let refusal = Reply::Refused {
            reason: "not here".into(),
        };
        assert_eq!(
            granted(vec![refusal], &[]).0,
            Err(GrantError::Call(CallError::Refused("not here".into())))
        );
        assert_eq!(granted(Vec::new(), &[]).0, Err(GrantError::Call(CallError::Closed)));
        assert_eq!(granted(vec![Reply::Done], &[]).0, Err(GrantError::Unexpected));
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
