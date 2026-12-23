//! Who made a change (docs/phase-32.md, E485): filled in by the server from the connection the change came over, never
//! from what the client says of itself.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The user at the server's own machine, over its local socket or the ssh bridge.
pub const LOCAL: &str = "local";

/// A paired Mac.
pub const MAC: &str = "mac";

/// A phone, over the network or the cloud.
pub const PHONE: &str = "phone";

/// The server itself, such as for a prompt it sends again after a restart.
pub const SERVER: &str = "server";

/// The device a prompt, an answer to a request or a folder's trust came from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Actor {
    /// What it is, an open name such as [`LOCAL`], [`MAC`] or [`PHONE`].
    pub kind: String,
    /// The server's id of the paired device, `None` for a client on the server's own machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The device's name as the user reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What a newer version says of it beyond that, passed on and stored as it came.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl Actor {
    /// An actor of `kind` without a device.
    pub fn of(kind: &str) -> Actor {
        Actor {
            kind: kind.to_owned(),
            ..Actor::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_actor_keeps_the_fields_a_newer_version_adds() {
        let came = r#"{"kind":"phone","device":"d1","name":"My phone","person":{"id":"p1"}}"#;
        let actor: Actor = serde_json::from_str(came).unwrap();
        assert_eq!((actor.kind.as_str(), actor.device.as_deref()), ("phone", Some("d1")));
        assert_eq!(serde_json::to_string(&actor).unwrap(), came);
        assert_eq!(serde_json::to_string(&Actor::of(LOCAL)).unwrap(), r#"{"kind":"local"}"#);
    }
}
