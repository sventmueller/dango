//! Where a connection comes from, as the server tells from its transport and its device and never from what the client
//! says of itself (docs/phase-32.md, E468).

use ide_thread::actor::{self, Actor};
use ide_wire::{ClientKind, DeviceKind};

#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    /// The local socket, which the ssh bridge ends at as well: the user of the server's machine.
    Local,
    /// A device over the network.
    Device(Peer),
}

/// A paired device as the server's book names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}

impl Origin {
    /// Whether its windows, its trust and its answers count as the user's at their own computer.
    pub fn is_the_users(&self) -> bool {
        match self {
            Origin::Local => true,
            Origin::Device(peer) => peer.kind == DeviceKind::Mac,
        }
    }

    /// Whom what comes from here is put down to (E485).
    pub fn actor(&self) -> Actor {
        let Origin::Device(peer) = self else {
            return Actor::of(actor::LOCAL);
        };
        Actor {
            device: Some(peer.id.clone()),
            name: Some(peer.name.clone()),
            ..Actor::of(match &peer.kind {
                DeviceKind::Mac => actor::MAC,
                DeviceKind::Phone => actor::PHONE,
                DeviceKind::Unknown(kind) => kind.kind(),
            })
        }
    }

    /// Whose trust a folder gets that a client from here trusts.
    pub fn asker(&self) -> Asker {
        Asker {
            actor: self.actor(),
            on_phone: !self.is_the_users(),
        }
    }

    /// The kind the status shows for a client from here that says it is `claimed`: no other device passes for a Mac.
    /// What a client may do follows from what it names, never from its kind.
    pub fn kind(&self, claimed: ClientKind) -> ClientKind {
        if claimed == ClientKind::Mac && !self.is_the_users() {
            ClientKind::Bridge
        } else {
            claimed
        }
    }
}

/// Who asks for a change of the list, as the server tells from the connection.
#[derive(Debug, Clone, PartialEq)]
pub struct Asker {
    pub actor: Actor,
    /// It is no client at a Mac or at the server's own machine, so the Mac shows where the trust came from.
    pub on_phone: bool,
}

impl Asker {
    /// `actor` on an iPhone.
    pub fn phone(actor: Actor) -> Asker {
        Asker { actor, on_phone: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(kind: DeviceKind) -> Origin {
        Origin::Device(Peer {
            id: "d1".into(),
            name: "My device".into(),
            kind,
        })
    }

    #[test]
    fn only_the_local_socket_and_a_registered_mac_count_as_a_mac() {
        let watch: DeviceKind = serde_json::from_str(r#""watch""#).unwrap();
        let (mac, phone) = (device(DeviceKind::Mac), device(DeviceKind::Phone));
        assert_eq!(Origin::Local.kind(ClientKind::Mac), ClientKind::Mac);
        assert_eq!(mac.kind(ClientKind::Mac), ClientKind::Mac);
        assert_eq!(phone.kind(ClientKind::Phone), ClientKind::Phone);
        assert!(!Origin::Local.asker().on_phone && !mac.asker().on_phone);
        for other in [phone, device(watch)] {
            assert_eq!(other.kind(ClientKind::Mac), ClientKind::Bridge, "{other:?}");
            assert!(other.asker().on_phone, "{other:?} may do no more than a phone");
        }
    }

    #[test]
    fn an_actor_is_the_device_the_server_knows() {
        assert_eq!(Origin::Local.actor(), Actor::of("local"));
        let actor = device(DeviceKind::Phone).actor();
        assert_eq!((actor.kind.as_str(), actor.device.as_deref()), ("phone", Some("d1")));
        assert_eq!(actor.name.as_deref(), Some("My device"));
        let watch = device(serde_json::from_str(r#""watch""#).unwrap());
        assert_eq!(watch.actor().kind, "watch");
    }
}
