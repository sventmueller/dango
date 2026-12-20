//! The handover from a server of 1.0.48, which speaks the protocols up to 4: after an update it still runs with the
//! user's work, and a client of this build asks it only for what ends it in good order, in the form it reads. Nothing
//! else in the workspace knows that form, and no other version needs one.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{ClientInfo, ClientKind, Status};

/// The protocols of the servers that know each call of [`Ask`].
const PROTOCOLS: (u32, u32) = (3, 4);

/// What a client asks such a server.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Hello {
        client: ClientKind,
        version: String,
    },
    Status,
    Restart,
    /// Answered with [`Said::Status`] where work keeps the server.
    RestartIfIdle,
    Shutdown,
}

/// The frame of `ask` as call `id`.
pub fn frame(id: i64, ask: &Ask) -> Vec<u8> {
    let call = match ask {
        Ask::Hello { client, version } => {
            json!({"call": "hello", "with": {"client": client, "version": version, "protocols": PROTOCOLS}})
        }
        Ask::Status => json!({"call": "status"}),
        Ask::Restart => json!({"call": "restart"}),
        Ask::RestartIfIdle => json!({"call": "restart_if_idle"}),
        Ask::Shutdown => json!({"call": "shutdown"}),
    };
    let message = json!({"type": "call", "id": id, "call": call});
    ide_process::framing::frame(message.to_string().as_bytes())
}

/// What such a server answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "reply", content = "with", rename_all = "snake_case")]
pub enum Said {
    Welcome {
        instance: String,
        version: String,
    },
    #[serde(deserialize_with = "status")]
    Status(Status),
    Done,
    Refused {
        reason: String,
    },
}

/// The status as it stood then: times in seconds, and no names where the server could not say what runs.
fn status<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Status, D::Error> {
    #[derive(Deserialize)]
    struct Older {
        instance: String,
        version: String,
        pid: u32,
        started: u64,
        clients: Vec<ClientInfo>,
        #[serde(default)]
        build: String,
        #[serde(default)]
        running: Option<Vec<String>>,
        #[serde(default)]
        unknown: bool,
    }
    let older = Older::deserialize(deserializer)?;
    Ok(Status {
        instance: older.instance,
        version: older.version,
        pid: older.pid,
        started_ms: older.started.saturating_mul(1000),
        clients: older.clients,
        build: older.build,
        unknown: older.unknown || older.running.is_none(),
        running: older.running.unwrap_or_default(),
        ..Status::default()
    })
}

/// The answer in a frame's body with the id of its call, `None` for what the server reports on its own.
pub fn read(body: &[u8]) -> serde_json::Result<Option<(i64, Said)>> {
    #[derive(Deserialize)]
    struct Older {
        #[serde(rename = "type")]
        kind: String,
        #[serde(default)]
        id: i64,
        #[serde(default)]
        reply: Value,
    }
    let Older { kind, id, reply } = serde_json::from_slice(body)?;
    if kind != "reply" {
        return Ok(None);
    }
    // Not as an enum tagged by `type`: what keeps unknown values reads raw JSON, which serde's buffer cannot give.
    serde_json::from_value(reply).map(|said| Some((id, said)))
}

/// The frame that refuses a client of 1.0.48 by the first body it sent, in the form it shows as another version;
/// `None` for any other body.
pub fn refusal_of(body: &[u8]) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Older {
        #[serde(rename = "type")]
        kind: String,
        id: i64,
        call: Value,
    }
    let Older { kind, id, call } = serde_json::from_slice(body).ok()?;
    if kind != "call" {
        return None;
    }
    let protocols = call.pointer("/with/protocols");
    let (oldest, newest) = protocols
        .and_then(|said| Deserialize::deserialize(said).ok())
        .unwrap_or(PROTOCOLS);
    let reason = crate::handshake::no_common_protocol(oldest, newest).reason;
    let message = json!({"type": "reply", "id": id, "reply": {"reply": "refused", "with": {"reason": reason}}});
    Some(ide_process::framing::frame(message.to_string().as_bytes()))
}

/// A server of 1.0.48 for the tests of the handover.
#[cfg(any(test, feature = "testing"))]
#[expect(clippy::indexing_slicing, reason = "a JSON value gives null for what it lacks")]
pub mod testing {
    use std::io::{BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{self, Receiver};

    use super::{Status, Value, json};

    /// Serves the client at the other end of `stream` as 1.0.48 did: it ends the connection on a first frame it cannot
    /// read, welcomes a client of its protocols, and then tells what it is `running` or agrees to end; gives the names
    /// of the calls it heard.
    pub fn serve(stream: UnixStream, running: Vec<String>) -> std::io::Result<Receiver<String>> {
        let (tell, heard) = mpsc::channel();
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut writer = stream;
        std::thread::spawn(move || {
            while let Ok(Some(body)) = ide_process::framing::read(&mut reader) {
                let read: Value = serde_json::from_slice(&body).unwrap_or_default();
                let Some(call) = read["call"]["call"].as_str() else {
                    let _ = writer.shutdown(std::net::Shutdown::Both);
                    return;
                };
                let _ = tell.send(call.to_owned());
                let status = || json!({"reply": "status", "with": recorded_status(&running)});
                let reply = match call {
                    "hello" => {
                        json!({"reply": "welcome", "with": {"instance": "old", "version": "1.0.48", "protocol": 4}})
                    }
                    "status" => status(),
                    "restart_if_idle" if !running.is_empty() => status(),
                    "restart" | "restart_if_idle" | "shutdown" => json!({"reply": "done"}),
                    _ => json!({"reply": "malformed", "with": {"reason": "not asked for in a handover"}}),
                };
                let event = json!({"type": "event", "seq": 1, "event": {"event": "session_fed", "with": {"id": 3}}});
                let reply = json!({"type": "reply", "id": read["id"], "reply": reply});
                for message in [event, reply] {
                    let frame = ide_process::framing::frame(message.to_string().as_bytes());
                    if writer.write_all(&frame).is_err() {
                        return;
                    }
                }
            }
        });
        Ok(heard)
    }

    fn recorded_status(running: &[String]) -> Value {
        json!({
            "instance": "old", "version": "1.0.48", "pid": 7, "started": 1_700_000_000,
            "clients": [{"kind": "mac", "version": "1.0.48"}], "build": "b", "icloud": null, "factory_off": null,
            "running": running,
        })
    }

    /// The status that server gives.
    pub fn status(running: &[&str]) -> Status {
        let running = running.iter().map(|name| (*name).to_owned()).collect();
        Status {
            instance: "old".into(),
            version: "1.0.48".into(),
            pid: 7,
            started_ms: 1_700_000_000_000,
            clients: vec![crate::ClientInfo {
                kind: crate::ClientKind::Mac,
                version: "1.0.48".into(),
            }],
            build: "b".into(),
            running,
            ..Status::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(frame: &[u8]) -> Value {
        let body = ide_process::framing::read(&mut &*frame).unwrap().unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The calls as 1.0.48 wrote them itself, with its protocols as the only difference in the hello.
    #[test]
    fn the_calls_are_those_of_1_0_48() {
        let hello = Ask::Hello {
            client: ClientKind::Mac,
            version: "1.0.49".into(),
        };
        for (ask, recorded) in [
            (
                hello,
                r#"{"type":"call","id":1,"call":{"call":"hello","with":{"client":"mac","version":"1.0.49","protocols":[3,4]}}}"#,
            ),
            (Ask::Status, r#"{"type":"call","id":1,"call":{"call":"status"}}"#),
            (Ask::Restart, r#"{"type":"call","id":1,"call":{"call":"restart"}}"#),
            (
                Ask::RestartIfIdle,
                r#"{"type":"call","id":1,"call":{"call":"restart_if_idle"}}"#,
            ),
            (Ask::Shutdown, r#"{"type":"call","id":1,"call":{"call":"shutdown"}}"#),
        ] {
            let recorded: Value = serde_json::from_str(recorded).unwrap();
            assert_eq!(body(&frame(1, &ask)), recorded);
        }
    }

    #[test]
    fn the_answers_of_1_0_48_read() {
        let said = |recorded: &str| read(recorded.as_bytes()).unwrap();
        let welcome = said(
            r#"{"type":"reply","id":1,"reply":{"reply":"welcome","with":{"instance":"i","version":"1.0.48","protocol":4}}}"#,
        );
        let expected = Said::Welcome {
            instance: "i".into(),
            version: "1.0.48".into(),
        };
        assert_eq!(welcome, Some((1, expected)));
        let status = said(
            r#"{"type":"reply","id":2,"reply":{"reply":"status","with":{"instance":"i","version":"1.0.48","pid":7,"started":12,"clients":[{"kind":"mac","version":"1.0.48"}],"build":"b","icloud":{"available":true,"reason":null,"push_registered":true,"pushes":3},"factory_off":null,"running":["claude"]}}}"#,
        );
        let Some((2, Said::Status(status))) = status else {
            panic!("no status: {status:?}");
        };
        assert_eq!((status.started_ms, status.running.len()), (12_000, 1));
        assert!(!status.unknown && !status.is_idle());
        let silent = said(
            r#"{"type":"reply","id":2,"reply":{"reply":"status","with":{"instance":"i","version":"1.0.48","pid":7,"started":12,"clients":[],"running":null}}}"#,
        );
        assert!(matches!(silent, Some((2, Said::Status(status))) if status.unknown && !status.is_idle()));
        assert_eq!(
            said(r#"{"type":"reply","id":3,"reply":{"reply":"done"}}"#),
            Some((3, Said::Done))
        );
        let refused = said(r#"{"type":"reply","id":3,"reply":{"reply":"refused","with":{"reason":"no"}}}"#);
        assert_eq!(refused, Some((3, Said::Refused { reason: "no".into() })));
        assert_eq!(
            said(r#"{"type":"event","seq":1,"event":{"event":"session_fed","with":{"id":3}}}"#),
            None
        );
    }

    #[test]
    fn a_client_of_1_0_48_is_refused_in_words_it_shows() {
        let hello = r#"{"type":"call","id":1,"call":{"call":"hello","with":{"client":"mac","version":"1.0.48","protocols":[1,4]}}}"#;
        let refusal = body(&refusal_of(hello.as_bytes()).unwrap());
        assert_eq!(
            refusal,
            json!({"type": "reply", "id": 1, "reply": {"reply": "refused", "with": {
                "reason": "client speaks protocols 1–4, server 6–6"}}})
        );
        let attach = r#"{"type":"call","id":1,"call":{"call":"attach","with":{"id":7,"columns":80,"rows":24}}}"#;
        assert!(refusal_of(attach.as_bytes()).is_some(), "its terminals say it too");
        for other in [
            r#"{"jsonrpc":"2.0","id":1,"method":"connection/hello"}"#,
            "{}",
            "no json",
        ] {
            assert_eq!(refusal_of(other.as_bytes()), None, "{other}");
        }
    }
}
