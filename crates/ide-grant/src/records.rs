//! The servers this Mac is connected to, as it knows them itself, and what the records in iCloud say of them.

use std::time::Duration;

use ide_companion::wire::PhoneCall;
use ide_companion::{
    Grant, GrantedPhone, KeyGrant, PhoneKey, Snapshot, from_json, grant_record, granted_fingerprint, phone_of_record,
    to_json,
};
use ide_core::explain::Explained;
use ide_server::Client;
use ide_wire::{Call, Reply, capability};

/// How long the server may take to say which certificate it shows.
const ASK: Duration = Duration::from_secs(5);
/// How long it may take to say under which ids it shows its sessions, which the first time has it look for them.
const SHOWN: Duration = Duration::from_secs(10);

/// A server this Mac is connected to, as it knows it itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    /// What the Mac calls it.
    pub(crate) name: String,
    /// The SHA-256 of its certificate in hexadecimal.
    pub(crate) fingerprint: String,
    /// The server proved that certificate to this Mac, or is its own, rather than that its machine said so over ssh.
    pub(crate) proven: bool,
    /// It is this Mac's own.
    pub(crate) here: bool,
    /// What it says its ids start with.
    pub(crate) prefix: Option<String>,
    /// The devices it let in; none where this Mac reached it directly, over which a server tells them nobody.
    pub(crate) devices: Vec<String>,
}

impl Own {
    /// The server at `client`, called `name`, which proved the certificate `pinned` where the Mac reached it directly;
    /// blocks, and `None` while it does not say which it shows.
    pub fn of(client: &Client, name: String, pinned: Option<String>) -> Option<Own> {
        Some(Own {
            name,
            fingerprint: Own::certificate(client, pinned.as_deref())?,
            proven: pinned.is_some(),
            here: false,
            prefix: prefix_of(client),
            devices: devices_of(client),
        })
    }

    /// The fingerprint of the certificate the server at `client` proved, as `pinned`, or says it shows; blocks, and
    /// `None` while it does not say.
    pub fn certificate(client: &Client, pinned: Option<&str>) -> Option<String> {
        if let Some(pinned) = pinned {
            return Some(pinned.to_owned());
        }
        match client.call(Call::Network, ASK) {
            Ok(Reply::Network(state)) => Some(state.fingerprint).filter(|fingerprint| !fingerprint.is_empty()),
            _ => None,
        }
    }

    /// This Mac's own server at `client`, as [`Own::of`].
    pub(crate) fn here(client: &Client, name: String) -> Option<Own> {
        Own::of(client, name, None).map(|own| Own {
            proven: true,
            here: true,
            ..own
        })
    }
}

/// The devices that have access at the server at `client`.
fn devices_of(client: &Client) -> Vec<String> {
    let devices = match client.call(Call::Devices, ASK) {
        Ok(Reply::Devices(list)) => list.devices,
        _ => Vec::new(),
    };
    (devices.into_iter())
        .filter(|device| !device.lapsed)
        .map(|device| device.id)
        .collect()
}

/// What the ids start with that the server at `client` shows an iPhone, whether it writes to iCloud or not.
fn prefix_of(client: &Client) -> Option<String> {
    let bridged = client.addon(capability::PHONE, &PhoneCall::Bridge, ASK).ok()?;
    let bridged = bridged
        .and_then(|prefix| prefix.read::<Option<String>>().ok())
        .flatten();
    let shown = || {
        let snapshot = client.addon(capability::PHONE, &PhoneCall::Snapshot, SHOWN).ok()??;
        snapshot.read::<Snapshot>().ok()?.prefix()
    };
    bridged.or_else(shown).filter(|prefix| is_prefix(prefix))
}

/// Whether `text` can be what ids start with, and part of a record's name in iCloud.
fn is_prefix(text: &str) -> bool {
    !text.is_empty() && text.len() <= 200 && (text.bytes()).all(|byte| byte.is_ascii_alphanumeric() || byte == b'.')
}

/// What the records in iCloud say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The iPhones that left a key and are not gone for good.
    pub(crate) phones: Vec<PhoneKey>,
    /// The servers handed on, by the fingerprint of their certificate.
    pub(crate) grants: Vec<(String, Handed)>,
}

/// How a server was handed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Handed {
    Keys(KeyGrant),
    Shared(Grant),
    /// With a record this Mac cannot read.
    Unreadable,
}

impl Handed {
    /// The device whose key the iPhones shared.
    pub(crate) fn shared(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => grant.shared.as_deref(),
            Handed::Shared(grant) => Some(&grant.credentials.device),
            Handed::Unreadable => None,
        }
    }

    pub(crate) fn phones(&self) -> &[GrantedPhone] {
        match self {
            Handed::Keys(grant) => &grant.phones,
            Handed::Shared(_) | Handed::Unreadable => &[],
        }
    }

    pub(crate) fn addresses(&self) -> &[String] {
        match self {
            Handed::Keys(grant) => &grant.addresses,
            Handed::Shared(grant) => &grant.addresses,
            Handed::Unreadable => &[],
        }
    }

    /// What the Mac that handed it on calls it.
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => Some(&grant.name),
            Handed::Shared(grant) => Some(&grant.name),
            Handed::Unreadable => None,
        }
    }

    pub(crate) fn prefix(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => grant.prefix.as_deref(),
            Handed::Shared(grant) => grant.prefix.as_deref(),
            Handed::Unreadable => None,
        }
    }

    pub(crate) fn set_prefix(&mut self, prefix: Option<&str>) {
        match self {
            Handed::Keys(grant) => grant.prefix = prefix.map(str::to_owned),
            Handed::Shared(grant) => grant.prefix = prefix.map(str::to_owned),
            Handed::Unreadable => {}
        }
    }

    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Handed::Keys(grant) => Some(to_json(grant)),
            Handed::Shared(grant) => Some(to_json(grant)),
            Handed::Unreadable => None,
        }
    }
}

impl Found {
    /// What `records` say at `now`, in seconds since 1970.
    pub fn of(records: Vec<(String, Option<String>)>, now: u64) -> Found {
        let mut found = Found::default();
        for (name, text) in records {
            if let Some(phone) = phone_of_record(&name) {
                let key = text.and_then(|text| from_json::<PhoneKey>(&text));
                (found.phones).extend(key.filter(|key| key.phone == phone && key.counts(now)));
            } else if let Some(fingerprint) = granted_fingerprint(&name) {
                let text = text.unwrap_or_default();
                let handed = (from_json(&text).map(Handed::Keys))
                    .or_else(|| from_json(&text).map(Handed::Shared))
                    .unwrap_or(Handed::Unreadable);
                found.grants.push((fingerprint.to_owned(), handed));
            }
        }
        found
    }

    pub(crate) fn grant(&self, fingerprint: &str) -> Option<&Handed> {
        (self.grants.iter())
            .find(|(known, _)| known == fingerprint)
            .map(|(_, handed)| handed)
    }

    /// Whether an iPhone that gets access to the server `own` could reach it.
    pub(crate) fn can_reach(&self, own: &Own) -> bool {
        (self.grant(&own.fingerprint)).is_some_and(|handed| !handed.addresses().is_empty())
    }

    pub(crate) fn grant_mut(&mut self, fingerprint: &str) -> Option<&mut Handed> {
        (self.grants.iter_mut())
            .find(|(known, _)| known == fingerprint)
            .map(|(_, handed)| handed)
    }

    pub(crate) fn set(&mut self, fingerprint: &str, handed: Handed) {
        match self.grant_mut(fingerprint) {
            Some(before) => *before = handed,
            None => self.grants.push((fingerprint.to_owned(), handed)),
        }
    }

    /// Takes the keys iPhones shared out of the records once an iPhone that has a key pair no longer needs them: it
    /// holds the server already, or that one is `connected` and registers it by its key.
    pub(crate) fn retire(&mut self, connected: &[&Own]) {
        if self.phones.is_empty() {
            return;
        }
        for (fingerprint, handed) in &mut self.grants {
            let Handed::Shared(grant) = handed else { continue };
            let holders: Vec<GrantedPhone> = (self.phones.iter())
                .filter(|phone| phone.holds.contains(fingerprint))
                .map(|phone| GrantedPhone {
                    phone: phone.phone.clone(),
                    public: None,
                })
                .collect();
            let registers = (connected.iter()).any(|own| own.fingerprint == *fingerprint);
            if holders.is_empty() && !registers {
                continue;
            }
            *handed = Handed::Keys(KeyGrant {
                name: std::mem::take(&mut grant.name),
                addresses: std::mem::take(&mut grant.addresses),
                fingerprint: fingerprint.clone(),
                phones: holders,
                shared: Some(std::mem::take(&mut grant.credentials.device)),
                prefix: grant.prefix.take(),
            });
        }
    }

    /// Drops the records of the servers called `removed`, which the user removed, but for those among `connected`.
    pub(crate) fn remove(&mut self, removed: &[String], connected: &[&Own]) {
        self.grants.retain(|(fingerprint, handed)| {
            let is_removed = (handed.name()).is_some_and(|name| removed.iter().any(|removed| removed == name));
            !is_removed || connected.iter().any(|own| own.fingerprint == *fingerprint)
        });
    }

    /// Drops the records the server `own` left behind with another certificate, where it proved its present one: those
    /// of a server this Mac calls the same and is not connected to, `connected` being those it is, with the same ids
    /// or at one of its addresses, which it then keeps. A name is the Mac's own word, so no other machine gets rid of a
    /// record like that.
    pub(crate) fn replace_stale(&mut self, own: &Own, connected: &[&Own]) {
        let Some(addresses) = self.grant(&own.fingerprint).map(|handed| handed.addresses().to_vec()) else {
            return;
        };
        if !own.proven {
            return;
        }
        let mut inherits = false;
        self.grants.retain(|(fingerprint, handed)| {
            let has_its_ids = own.prefix.is_some() && handed.prefix() == own.prefix.as_deref();
            let is_stale = handed.name() == Some(&own.name)
                && (has_its_ids || handed.addresses().iter().any(|address| addresses.contains(address)))
                && (connected.iter()).all(|own| own.fingerprint != *fingerprint);
            inherits |= is_stale && has_its_ids;
            !is_stale
        });
        if inherits && let Some(handed) = self.grant_mut(&own.fingerprint) {
            handed.set_prefix(own.prefix.as_deref());
        }
    }

    /// Notes what the ids of the server `own` start with in its record. What this Mac's own server says counts against
    /// everyone else's word; another machine's counts where no other record has it, `published`, the snapshots iCloud
    /// holds, name no Mac that goes by it, and it is not this Mac's, whose ids start with `mac`.
    pub(crate) fn vouch(&mut self, own: &Own, published: &[String], mac: Option<&str>) -> Result<(), Explained> {
        let Some(prefix) = own.prefix.as_deref() else {
            return Ok(());
        };
        let others = (self.grants.iter_mut())
            .filter(|(known, handed)| *known != own.fingerprint && handed.prefix() == Some(prefix));
        if own.here {
            for (_, handed) in others {
                handed.set_prefix(None);
            }
            if self.grant(&own.fingerprint).is_none() && !self.phones.is_empty() {
                let grant = KeyGrant {
                    name: own.name.clone(),
                    addresses: Vec::new(),
                    fingerprint: own.fingerprint.clone(),
                    phones: Vec::new(),
                    shared: None,
                    prefix: None,
                };
                self.set(&own.fingerprint, Handed::Keys(grant));
            }
        } else {
            let anothers = others.count() > 0;
            let known = self
                .grant(&own.fingerprint)
                .is_some_and(|handed| handed.prefix() == Some(prefix));
            let this_macs = mac.is_some_and(|mac| prefix.starts_with(mac));
            if anothers || this_macs || (!known && published.iter().any(|record| *record == snapshot_record(prefix))) {
                return Err(Explained("it says its ids are another server's".to_owned()));
            }
        }
        if let Some(handed) = self.grant_mut(&own.fingerprint) {
            handed.set_prefix(Some(prefix));
        }
        Ok(())
    }

    /// The snapshot in iCloud that would say another Mac goes by what the server `own` says its ids start with, where
    /// that is still to be found out.
    pub(crate) fn to_look_up(&self, own: &Own) -> Option<String> {
        let prefix = own.prefix.as_deref().filter(|_| !own.here)?;
        let handed = self.grant(&own.fingerprint)?;
        (handed.prefix() != Some(prefix)).then(|| snapshot_record(prefix))
    }

    /// Whether one of the `records`, by their names, hands on a server called `name`.
    pub(crate) fn hands_on(&self, name: &str, records: &[String]) -> bool {
        (self.grants.iter())
            .any(|(fingerprint, handed)| handed.name() == Some(name) && records.contains(&grant_record(fingerprint)))
    }

    /// The names of the records of `before` that are to go.
    pub(crate) fn gone(&self, before: &[(String, Handed)]) -> Vec<String> {
        (before.iter())
            .filter(|(fingerprint, _)| self.grant(fingerprint).is_none())
            .map(|(fingerprint, _)| grant_record(fingerprint))
            .collect()
    }

    /// The names and the texts of the records that are to change from what they were `before`.
    pub(crate) fn changes(&self, before: &[(String, Handed)]) -> Vec<(String, String)> {
        (self.grants.iter())
            .filter(|grant| !before.contains(grant))
            .filter_map(|(fingerprint, handed)| Some((grant_record(fingerprint), handed.text()?)))
            .collect()
    }
}

/// The record iCloud keeps the snapshot of the server under whose ids start with `prefix`.
fn snapshot_record(prefix: &str) -> String {
    format!("mac-{prefix}")
}

#[cfg(test)]
mod tests {
    use super::is_prefix;

    #[test]
    fn what_cannot_start_an_id_is_no_prefix() {
        assert!(is_prefix("00ff.6465.0"));
        for nonsense in ["", "a-b", "a b", "ä", &"a".repeat(201)] {
            assert!(!is_prefix(nonsense), "{nonsense}");
        }
    }
}
