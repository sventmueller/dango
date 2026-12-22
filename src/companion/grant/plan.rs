//! What the iPhones lack at a server this Mac is connected to, and the records that hand it on, worked out from what
//! iCloud holds and what the user said of each iPhone.

use std::time::Duration;

use ide_companion::wire::PhoneCall;
use ide_companion::{
    Grant, GrantedPhone, KeyGrant, PhoneKey, Snapshot, from_json, grant_record, granted_fingerprint, handed_only,
    is_private, is_tailnet_name, phone_of_record, to_json,
};
use ide_core::explain::Explained;
use ide_server::Client;
use ide_server::grant::{Again, Enroll, Lapsed, Reachable};
use ide_wire::{Call, Reply, capability};

use super::phones::{Asked, Phones, Standing};

/// How long the server may take to say which certificate it shows.
const ASK: Duration = Duration::from_secs(5);
/// How long it may take to say under which ids it shows its sessions, which the first time has it look for them.
const SHOWN: Duration = Duration::from_secs(10);

/// A server this Mac is connected to, as it knows it itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::companion) struct Own {
    /// What the Mac calls it.
    pub(super) name: String,
    /// The SHA-256 of its certificate in hexadecimal.
    pub(super) fingerprint: String,
    /// The server proved that certificate to this Mac, or is its own, rather than that its machine said so over ssh.
    pub(super) proven: bool,
    /// It is this Mac's own.
    pub(super) here: bool,
    /// What it says its ids start with.
    pub(super) prefix: Option<String>,
    /// The devices it let in; none where this Mac reached it directly, over which a server tells them nobody.
    pub(super) devices: Vec<String>,
}

impl Own {
    /// The server at `client`, called `name`, which proved the certificate `pinned` where the Mac reached it directly;
    /// blocks, and `None` while it does not say which it shows.
    pub(in crate::companion) fn of(client: &Client, name: String, pinned: Option<String>) -> Option<Own> {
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
    pub(in crate::companion) fn certificate(client: &Client, pinned: Option<&str>) -> Option<String> {
        if let Some(pinned) = pinned {
            return Some(pinned.to_owned());
        }
        match client.call(Call::Network, ASK) {
            Ok(Reply::Network(state)) => Some(state.fingerprint).filter(|fingerprint| !fingerprint.is_empty()),
            _ => None,
        }
    }

    /// This Mac's own server at `client`, as [`Own::of`].
    pub(super) fn here(client: &Client, name: String) -> Option<Own> {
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

/// What `ide-server grant` printed, `None` when it printed nothing of the kind.
pub(super) fn parsed(printed: &str) -> Option<Reachable> {
    from_json(printed.trim())
}

/// What the records in iCloud say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// The iPhones that left a key and are not gone for good.
    pub(super) phones: Vec<PhoneKey>,
    /// The servers handed on, by the fingerprint of their certificate.
    pub(super) grants: Vec<(String, Handed)>,
}

/// How a server was handed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Handed {
    Keys(KeyGrant),
    Shared(Grant),
    /// With a record this Mac cannot read.
    Unreadable,
}

impl Handed {
    /// The device whose key the iPhones shared.
    pub(super) fn shared(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => grant.shared.as_deref(),
            Handed::Shared(grant) => Some(&grant.credentials.device),
            Handed::Unreadable => None,
        }
    }

    pub(super) fn phones(&self) -> &[GrantedPhone] {
        match self {
            Handed::Keys(grant) => &grant.phones,
            Handed::Shared(_) | Handed::Unreadable => &[],
        }
    }

    fn addresses(&self) -> &[String] {
        match self {
            Handed::Keys(grant) => &grant.addresses,
            Handed::Shared(grant) => &grant.addresses,
            Handed::Unreadable => &[],
        }
    }

    /// What the Mac that handed it on calls it.
    fn name(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => Some(&grant.name),
            Handed::Shared(grant) => Some(&grant.name),
            Handed::Unreadable => None,
        }
    }

    fn prefix(&self) -> Option<&str> {
        match self {
            Handed::Keys(grant) => grant.prefix.as_deref(),
            Handed::Shared(grant) => grant.prefix.as_deref(),
            Handed::Unreadable => None,
        }
    }

    fn set_prefix(&mut self, prefix: Option<&str>) {
        match self {
            Handed::Keys(grant) => grant.prefix = prefix.map(str::to_owned),
            Handed::Shared(grant) => grant.prefix = prefix.map(str::to_owned),
            Handed::Unreadable => {}
        }
    }

    fn text(&self) -> Option<String> {
        match self {
            Handed::Keys(grant) => Some(to_json(grant)),
            Handed::Shared(grant) => Some(to_json(grant)),
            Handed::Unreadable => None,
        }
    }
}

impl Found {
    /// What `records` say at `now`, in seconds since 1970.
    pub(super) fn of(records: Vec<(String, Option<String>)>, now: u64) -> Found {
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

    pub(super) fn grant(&self, fingerprint: &str) -> Option<&Handed> {
        (self.grants.iter())
            .find(|(known, _)| known == fingerprint)
            .map(|(_, handed)| handed)
    }

    /// Whether an iPhone that gets access to the server `own` could reach it.
    pub(super) fn can_reach(&self, own: &Own) -> bool {
        (self.grant(&own.fingerprint)).is_some_and(|handed| !handed.addresses().is_empty())
    }

    fn grant_mut(&mut self, fingerprint: &str) -> Option<&mut Handed> {
        (self.grants.iter_mut())
            .find(|(known, _)| known == fingerprint)
            .map(|(_, handed)| handed)
    }

    fn set(&mut self, fingerprint: &str, handed: Handed) {
        match self.grant_mut(fingerprint) {
            Some(before) => *before = handed,
            None => self.grants.push((fingerprint.to_owned(), handed)),
        }
    }

    /// Takes the keys iPhones shared out of the records once an iPhone that has a key pair no longer needs them: it
    /// holds the server already, or that one is `connected` and registers it by its key.
    pub(super) fn retire(&mut self, connected: &[&Own]) {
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
    pub(super) fn remove(&mut self, removed: &[String], connected: &[&Own]) {
        self.grants.retain(|(fingerprint, handed)| {
            let is_removed = (handed.name()).is_some_and(|name| removed.iter().any(|removed| removed == name));
            !is_removed || connected.iter().any(|own| own.fingerprint == *fingerprint)
        });
    }

    /// Drops the records the server `own` left behind with another certificate, where it proved its present one: those
    /// of a server this Mac calls the same and is not connected to, `connected` being those it is, with the same ids
    /// or at one of its addresses, which it then keeps. A name is the Mac's own word, so no other machine gets rid of a
    /// record like that.
    pub(super) fn replace_stale(&mut self, own: &Own, connected: &[&Own]) {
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
    pub(super) fn vouch(&mut self, own: &Own, published: &[String], mac: Option<&str>) -> Result<(), Explained> {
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
    pub(super) fn to_look_up(&self, own: &Own) -> Option<String> {
        let prefix = own.prefix.as_deref().filter(|_| !own.here)?;
        let handed = self.grant(&own.fingerprint)?;
        (handed.prefix() != Some(prefix)).then(|| snapshot_record(prefix))
    }

    /// Whether one of the `records`, by their names, hands on a server called `name`.
    pub(super) fn hands_on(&self, name: &str, records: &[String]) -> bool {
        (self.grants.iter())
            .any(|(fingerprint, handed)| handed.name() == Some(name) && records.contains(&grant_record(fingerprint)))
    }

    /// The names of the records of `before` that are to go.
    pub(super) fn gone(&self, before: &[(String, Handed)]) -> Vec<String> {
        (before.iter())
            .filter(|(fingerprint, _)| self.grant(fingerprint).is_none())
            .map(|(fingerprint, _)| grant_record(fingerprint))
            .collect()
    }

    /// The names and the texts of the records that are to change from what they were `before`.
    pub(super) fn changes(&self, before: &[(String, Handed)]) -> Vec<(String, String)> {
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

/// What is to happen at a server for the iPhones.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    /// What it is asked for, `None` when nothing.
    pub(super) wanted: Option<Enroll>,
    /// The server is asked where it is reached though nothing is wanted, as it may have moved, got a name in the
    /// tailnet or been let into the local network since.
    locate: bool,
    /// The iPhones that its record names after that: those that hold the server already, and those with a public key
    /// once the server registered that.
    names: Vec<(String, Option<String>)>,
    /// The iPhones that get access once the user said yes.
    pub(super) ask: Vec<Asked>,
    /// Those the server refused, which are asked about unless the user revoked them there.
    refused: Vec<Asked>,
    /// Those the user let in before, each with its public key and when that was.
    known: Vec<(String, String, u64)>,
}

/// What came of a [`Plan`] for the iPhones it is about.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Answered {
    /// Those the user is to be asked about.
    pub(super) ask: Vec<Asked>,
    /// Those the settings only list, as the user revoked them at the server.
    pub(super) list: Vec<Asked>,
    /// Those the user let in, and when, that the server has no more and did not take again.
    pub(super) withdrawn: Vec<(String, u64)>,
}

impl Plan {
    /// What the server is asked, `None` when nothing.
    pub(super) fn asked(&self) -> Option<Enroll> {
        self.wanted.clone().or_else(|| self.locate.then(Enroll::default))
    }

    /// What comes of it where the server `made` this of what was wanted.
    pub(super) fn answered(&self, made: Option<&Reachable>) -> Answered {
        let mut answered = Answered {
            ask: self.ask.clone(),
            ..Answered::default()
        };
        if let Some(reachable) = made {
            let lacks = |public: &String| !reachable.enrolled.contains(public);
            let (list, ask): (Vec<Asked>, Vec<Asked>) = (self.refused.iter())
                .filter(|asked| lacks(&asked.public))
                .cloned()
                .partition(|asked| reachable.revoked.contains(&asked.public));
            answered.ask.extend(ask);
            answered.list = list;
            let withdrawn = self.known.iter().filter(|(_, public, _)| lacks(public));
            answered.withdrawn = withdrawn.map(|(phone, _, since)| (phone.clone(), *since)).collect();
        }
        answered
    }
}

/// What the iPhones `found` lack at the server `own` at `now`, as far as the user lets them have it. What the records
/// say of them only ever asks for less: whether the user revoked one is the server's word and this Mac's.
pub(super) fn plan(found: &Found, phones: &Phones, own: &Own, now: u64) -> Plan {
    let mut plan = Plan::default();
    if found.phones.is_empty() {
        return plan;
    }
    let grant = found.grant(&own.fingerprint);
    let shared = grant.and_then(Handed::shared);
    let (mut enroll, mut again) = (Enroll::default(), Vec::new());
    for phone in &found.phones {
        let listed = (grant.map(Handed::phones).unwrap_or_default().iter()).find(|listed| listed.phone == phone.phone);
        let claimed = (phone.refused.iter())
            .find(|refused| refused.fingerprint == own.fingerprint)
            .map(|refused| refused.device.as_str());
        let is_shared = claimed.is_some() && claimed == shared && listed.is_none_or(|listed| listed.public.is_none());
        let standing = phones.standing(phone);
        if standing == Standing::Refused || (claimed.is_none() && listed.is_some()) {
            continue;
        }
        if claimed.is_none() && phone.holds.contains(&own.fingerprint) {
            plan.names.push((phone.phone.clone(), None));
            continue;
        }
        let told = phones.told(phone, claimed);
        match standing {
            Standing::Refused => continue,
            Standing::Allowed => {
                if !phones.was_at(&phone.phone, &own.fingerprint) {
                    enroll.enroll.push(phone.public.clone());
                } else if is_shared {
                    again.push(phone.public.clone());
                } else {
                    let had = phones.told(phone, None).devices.into_iter();
                    enroll.lapsed.extend(had.map(|device| Lapsed {
                        device,
                        public: phone.public.clone(),
                    }));
                }
                plan.known
                    .push((phone.phone.clone(), phone.public.clone(), told.at_ms / 1000));
            }
            Standing::Unknown => {
                let moves = (claimed.filter(|_| is_shared))
                    .is_some_and(|device| phones.is_moving(&own.fingerprint, device, now));
                if moves {
                    again.push(phone.public.clone());
                } else if claimed.is_none() || is_shared {
                    plan.ask.push(Asked::of(phone));
                    continue;
                }
                plan.refused.push(Asked::of(phone));
            }
        }
        enroll.allowed.push(told);
        plan.names.push((phone.phone.clone(), Some(phone.public.clone())));
    }
    enroll.again = shared.filter(|_| !again.is_empty()).map(|shared| Again {
        shared: shared.to_owned(),
        enroll: again,
    });
    let handed_on = matches!(grant, Some(Handed::Keys(grant)) if !grant.addresses.is_empty());
    plan.locate = true;
    if !handed_on || enroll != Enroll::default() {
        plan.wanted = Some(enroll);
    }
    plan
}

/// Takes into `found` how the server `own` is handed on after it `made` what the `plan` wants; an error when that is
/// about another server or says where nobody reaches it.
pub(super) fn take_in(found: &mut Found, own: &Own, plan: &Plan, made: Option<Reachable>) -> Result<(), Explained> {
    let before = found.grant(&own.fingerprint);
    let Some(made) = made else {
        if let Some(Handed::Keys(grant)) = before
            && !plan.names.is_empty()
        {
            let phones = named(&grant.phones, plan, &[]);
            let grant = KeyGrant {
                phones,
                ..grant.clone()
            };
            found.set(&own.fingerprint, Handed::Keys(grant));
        }
        return Ok(());
    };
    let addresses = reached(own, before, &made.fingerprint, made.addresses)?;
    let grant = KeyGrant {
        name: own.name.clone(),
        addresses,
        fingerprint: own.fingerprint.clone(),
        phones: named(before.map(Handed::phones).unwrap_or_default(), plan, &made.enrolled),
        shared: before.and_then(Handed::shared).map(str::to_owned),
        prefix: before.and_then(Handed::prefix).map(str::to_owned),
    };
    found.set(&own.fingerprint, Handed::Keys(grant));
    Ok(())
}

/// The iPhones `before` and those the `plan` names, one with a public key only where that is among `enrolled`.
fn named(before: &[GrantedPhone], plan: &Plan, enrolled: &[String]) -> Vec<GrantedPhone> {
    let new: Vec<GrantedPhone> = (plan.names.iter())
        .filter(|(_, public)| public.as_ref().is_none_or(|public| enrolled.contains(public)))
        .map(|(phone, public)| GrantedPhone {
            phone: phone.clone(),
            public: public.clone(),
        })
        .collect();
    (before.iter())
        .filter(|phone| new.iter().all(|new| new.phone != phone.phone))
        .cloned()
        .chain(new.iter().cloned())
        .collect()
}

/// Those of `addresses` the server `own` is handed on with, which it gave as the one with the certificate
/// `fingerprint`, after it was handed on as `before`.
fn reached(
    own: &Own,
    before: Option<&Handed>,
    fingerprint: &str,
    addresses: Vec<String>,
) -> Result<Vec<String>, Explained> {
    if fingerprint != own.fingerprint {
        return Err(Explained("it answered for another server".to_owned()));
    }
    let mut addresses = handed_only(addresses);
    if addresses.is_empty() {
        return Err(Explained(
            "it gave no address in the tailnet or a private network".to_owned(),
        ));
    }
    let before = before.map(Handed::addresses);
    if let Some(before) = before
        && !own.proven
        && !is_at_one_of(before, &addresses)
    {
        return Err(Explained(
            "its machine says it is a server handed on before, at other addresses".to_owned(),
        ));
    }
    let named = |address: &&String| host(address).is_some_and(is_tailnet_name);
    if !addresses.iter().any(|address| named(&address))
        && let Some(name) = before.unwrap_or_default().iter().find(named)
        && is_at_one_of(before.unwrap_or_default(), &addresses)
    {
        // The resolver did not answer this time.
        addresses.insert(0, name.clone());
    }
    Ok(addresses)
}

/// Whether a server handed on at `before` is still at one of those among `addresses`. An address in a private network
/// counts only where it had no other, as every network has the same ones.
fn is_at_one_of(before: &[String], addresses: &[String]) -> bool {
    let is_own = |address: &&String| !is_in_private_network(address);
    let only_private = !before.iter().any(|address| is_own(&address));
    (before.iter())
        .filter(|address| only_private || is_own(address))
        .any(|address| addresses.contains(address))
}

fn is_in_private_network(address: &str) -> bool {
    (address.parse::<std::net::SocketAddr>()).is_ok_and(|address| is_private(address.ip()))
}

/// The host of `address`, a name with a port.
fn host(address: &str) -> Option<&str> {
    address.rsplit_once(':').map(|(host, _)| host)
}

#[cfg(test)]
mod tests;
