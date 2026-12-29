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

/// Another agent, which acts through the server's tools.
pub const AGENT: &str = "agent";

/// Another of the user's servers, which this one is connected with.
pub const LINKED: &str = "linked";

/// The entry of [`Actor::more`] in which an [`AGENT`] that leads what it opened names itself.
const LEADER: &str = "leader";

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

    /// The agent called `name`, which leads what it opens as `leader`.
    pub fn agent(name: &str, leader: Option<&str>) -> Actor {
        let more = leader.map(|leader| (LEADER.to_owned(), Value::from(leader)));
        Actor {
            kind: AGENT.to_owned(),
            name: Some(name.to_owned()),
            more: more.into_iter().collect(),
            ..Actor::default()
        }
    }

    /// The server `id` that this one is connected with, by its name.
    pub fn linked(id: &str, name: &str) -> Actor {
        Actor {
            kind: LINKED.to_owned(),
            device: Some(id.to_owned()),
            name: Some(name.to_owned()),
            ..Actor::default()
        }
    }

    /// The id of the other server that acted, where one did.
    pub fn linked_server(&self) -> Option<&str> {
        self.device.as_deref().filter(|_| self.kind == LINKED)
    }

    /// Which agent leads what this one opened, where an agent did and still does.
    pub fn leader(&self) -> Option<&str> {
        self.more.get(LEADER)?.as_str().filter(|_| self.kind == AGENT)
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

    #[test]
    fn only_another_server_acts_as_one() {
        let linked = Actor::linked("ab12", "evo-1");
        let kept: Actor = serde_json::from_str(&serde_json::to_string(&linked).unwrap()).unwrap();
        assert_eq!((kept.linked_server(), kept.leader()), (Some("ab12"), None));
        let phone = Actor {
            kind: PHONE.to_owned(),
            ..linked
        };
        assert_eq!(phone.linked_server(), None);
    }

    #[test]
    fn only_an_agent_leads() {
        let agent = Actor::agent("Fix", Some("t1"));
        let kept: Actor = serde_json::from_str(&serde_json::to_string(&agent).unwrap()).unwrap();
        assert_eq!((kept.leader(), &kept), (Some("t1"), &agent));
        assert_eq!(Actor::agent("Fix", None).leader(), None);
        let other = Actor {
            kind: PHONE.to_owned(),
            ..agent
        };
        assert_eq!(other.leader(), None);
    }
}
