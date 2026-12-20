//! The iPhones this Mac knows, each with the user's yes or no: one nobody here knows yet gets access to no server
//! before the user said so (docs/phase-32.md, E466).

use std::time::Duration;

use ide_companion::PhoneKey;
use ide_core::settings::{Key, Sharing};
use ide_server::grant::Allowed;
use ide_server::net::PublicKey;
use serde::{Deserialize, Serialize};

use super::plan::Found;

/// What this Mac knows of the user's iPhones.
pub(crate) const PHONES: Key<Phones> = Key::user("iphoneAccess", Sharing::PerMac, Phones::default);

/// How long after this Mac first looked an iPhone that shared a device moves to its own key without a question.
const MOVING: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long after a no the user is asked about no other iPhone.
const QUIET: Duration = Duration::from_secs(24 * 60 * 60);
/// How many iPhones the settings list that nobody was asked about, so iCloud cannot fill them.
const LISTED: usize = 20;
/// How much of an iPhone's name the question shows.
const NAME: usize = 40;

/// The iPhones and what the Macs had handed on before this one kept them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Phones {
    /// When this Mac first looked, in seconds since 1970.
    looked: Option<u64>,
    /// The devices iPhones shared then by what iCloud said, each with the certificate of its server.
    shared: Vec<(String, String)>,
    known: Vec<Known>,
    /// When the user last said no to a question, in seconds since 1970.
    refused: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Known {
    phone: String,
    /// The public key it had when this Mac last took it for this iPhone.
    #[serde(default)]
    public: String,
    #[serde(default)]
    name: String,
    allowed: bool,
    /// Nobody was asked about it yet; the settings list it all the same.
    #[serde(default)]
    unasked: bool,
    /// When the user let it in, in seconds since 1970; 0 for one that was in use before.
    #[serde(default)]
    since: u64,
    /// The devices servers keep for its keys, the older ones included.
    #[serde(default)]
    devices: Vec<String>,
    /// The certificates of the servers it has or had access to since the user let it in.
    #[serde(default)]
    servers: Vec<String>,
}

impl Known {
    /// Takes `public` for its key.
    fn set_public(&mut self, public: &str) {
        for device in [device_of(&self.public), device_of(public)].into_iter().flatten() {
            if !self.devices.contains(&device) {
                self.devices.push(device);
            }
        }
        public.clone_into(&mut self.public);
    }
}

/// An iPhone the user is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(super) phone: String,
    pub(super) public: String,
    pub(super) name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    Allowed,
    Refused,
    /// The user was not asked yet, or it comes with a key its earlier one does not vouch for.
    Unknown,
}

impl Phones {
    /// Takes the iPhones for known that already have access when this Mac looks for the first time, so nobody is asked
    /// about one that was in use before: those for whose public key a server among `live`, each with its certificate
    /// and the devices it let in, has one. What iCloud says of them lets nobody in.
    pub(super) fn first_look(&mut self, found: &Found, live: &[(String, Vec<String>)], now: u64) {
        if self.looked.is_some() {
            return;
        }
        self.looked = Some(now);
        self.shared = (found.grants.iter())
            .filter_map(|(fingerprint, handed)| Some((fingerprint.clone(), handed.shared()?.to_owned())))
            .collect();
        for phone in &found.phones {
            let Some(device) = device_of(&phone.public) else {
                continue;
            };
            let servers: Vec<String> = (live.iter())
                .filter(|(_, devices)| devices.contains(&device))
                .map(|(server, _)| server.clone())
                .collect();
            if servers.is_empty() || self.known.iter().any(|known| known.phone == phone.phone) {
                continue;
            }
            self.known.push(Known {
                phone: phone.phone.clone(),
                public: phone.public.clone(),
                name: shown_name(phone.name.as_deref()),
                allowed: true,
                unasked: false,
                since: 0,
                devices: vec![device],
                servers,
            });
        }
    }

    /// Leaves of the devices iPhones shared before only those a server among `live` still lists.
    pub(super) fn confirm(&mut self, live: &[(String, Vec<String>)]) {
        (self.shared).retain(|(server, device)| {
            (live.iter()).any(|(fingerprint, devices)| fingerprint == server && devices.contains(device))
        });
    }

    pub(super) fn standing(&self, phone: &PhoneKey) -> Standing {
        match self.known.iter().find(|known| known.phone == phone.phone) {
            Some(known) if known.allowed && is_its_key(&known.public, phone) => Standing::Allowed,
            Some(known) if !known.allowed && !known.unasked => Standing::Refused,
            Some(_) | None => Standing::Unknown,
        }
    }

    /// Whether the iPhone `phone`, which the user let in, had access to the server with the certificate `fingerprint`
    /// since then.
    pub(super) fn was_at(&self, phone: &str, fingerprint: &str) -> bool {
        (self.known.iter())
            .find(|known| known.phone == phone)
            .is_some_and(|known| known.servers.iter().any(|server| server == fingerprint))
    }

    /// What a server is told of `phone`: its devices, with `claimed`, the one it says it was refused as, and when the
    /// user let it in.
    pub(super) fn told(&self, phone: &PhoneKey, claimed: Option<&str>) -> Allowed {
        let known =
            (self.known.iter()).find(|known| known.phone == phone.phone && self.standing(phone) == Standing::Allowed);
        let mut devices = known.map(|known| known.devices.clone()).unwrap_or_default();
        devices.extend(claimed.map(str::to_owned));
        Allowed {
            public: phone.public.clone(),
            devices,
            at_ms: known.map_or(0, |known| known.since.saturating_mul(1000)),
        }
    }

    /// Whether iPhones shared `device` at the server with the certificate `fingerprint` before this Mac kept them, and
    /// may still be moving to keys of their own at `now`.
    pub(super) fn is_moving(&self, fingerprint: &str, device: &str, now: u64) -> bool {
        self.moves(now) && (self.shared.iter()).any(|(server, shared)| server == fingerprint && shared == device)
    }

    fn moves(&self, now: u64) -> bool {
        (self.looked).is_some_and(|looked| now <= looked.saturating_add(MOVING.as_secs()))
    }

    /// Takes in the names and renewed keys of the iPhones in `found`, and where the allowed ones have access: at the
    /// servers they say they hold, and at those that `enrolled` their public key, each by its certificate. One nobody
    /// was asked about goes with its record.
    pub(super) fn note(&mut self, found: &Found, enrolled: &[(String, String)]) {
        (self.known).retain(|known| !known.unasked || found.phones.iter().any(|phone| phone.phone == known.phone));
        for phone in &found.phones {
            let Some(known) = self.known.iter_mut().find(|known| known.phone == phone.phone) else {
                continue;
            };
            if !is_its_key(&known.public, phone) {
                continue;
            }
            known.set_public(&phone.public);
            if phone.name.is_some() {
                known.name = shown_name(phone.name.as_deref());
            }
            if !known.allowed {
                continue;
            }
            let held = phone.holds.iter().filter(|held| found.grant(held).is_some());
            let registered = (enrolled.iter()).filter(|(_, public)| *public == phone.public);
            for server in held.chain(registered.map(|(server, _)| server)) {
                if !known.servers.contains(server) {
                    known.servers.push(server.clone());
                }
            }
        }
    }

    /// Remembers the user's answer about `asked` at `now`.
    pub(super) fn answer(&mut self, asked: &Asked, allowed: bool, now: u64) {
        let mut known = (self.known.iter().position(|known| known.phone == asked.phone))
            .map_or_else(|| Known::of(asked), |place| self.known.remove(place));
        known.set_public(&asked.public);
        known.name.clone_from(&asked.name);
        known.unasked = false;
        known.allowed = false;
        self.known.push(known);
        if allowed {
            self.allow(&asked.phone, now);
        } else {
            self.refused = Some(now);
        }
    }

    /// Lets the iPhone `phone` in at `now`, which the settings list as refused.
    pub(super) fn allow(&mut self, phone: &str, now: u64) {
        for known in self.known.iter_mut().filter(|known| known.phone == phone) {
            known.allowed = true;
            known.unasked = false;
            known.since = now;
            known.servers.clear();
        }
    }

    /// Whether the user said no so recently that `now` is no time for another question.
    pub(super) fn is_quiet(&self, now: u64) -> bool {
        (self.refused).is_some_and(|refused| now.abs_diff(refused) < QUIET.as_secs())
    }

    /// Has the settings list `asked`, whom nobody was asked about.
    pub(super) fn list(&mut self, asked: &Asked) {
        let listed = self.known.iter().filter(|known| known.unasked).count();
        match self.known.iter_mut().find(|known| known.phone == asked.phone) {
            Some(known) if known.unasked => {
                *known = Known::of(asked);
            }
            Some(_) => {}
            None if listed < LISTED => self.known.push(Known::of(asked)),
            None => {}
        }
    }

    /// The user took the access of `device` at a server: the iPhone it belongs to gets none anywhere before the user
    /// lets it in again.
    pub(super) fn revoked(&mut self, device: &str) {
        for known in (self.known.iter_mut()).filter(|known| known.devices.iter().any(|kept| kept == device)) {
            known.allowed = false;
        }
    }

    /// A server has the iPhone `phone` no more, which the user let in at `since`, and did not take it again; a yes the
    /// user gave meanwhile stands.
    pub(super) fn withdraw(&mut self, phone: &str, since: u64) {
        for known in (self.known.iter_mut()).filter(|known| known.phone == phone && known.since == since) {
            known.allowed = false;
        }
    }

    /// The id, the name and the start of the key of each iPhone that is not let in.
    pub(crate) fn refused(&self) -> Vec<(String, String, String)> {
        (self.known.iter().filter(|known| !known.allowed))
            .map(|known| {
                let mark = ide_companion::key_mark(&known.public);
                (known.phone.clone(), known.name.clone(), mark)
            })
            .collect()
    }
}

impl Asked {
    pub(super) fn of(phone: &PhoneKey) -> Asked {
        Asked {
            phone: phone.phone.clone(),
            public: phone.public.clone(),
            name: shown_name(phone.name.as_deref()),
        }
    }
}

impl Known {
    /// One nobody was asked about yet.
    fn of(asked: &Asked) -> Known {
        Known {
            phone: asked.phone.clone(),
            public: asked.public.clone(),
            name: asked.name.clone(),
            allowed: false,
            unasked: true,
            since: 0,
            devices: device_of(&asked.public).into_iter().collect(),
            servers: Vec::new(),
        }
    }
}

/// Whether `phone` left the key `public` or a newer one that this one vouches for.
fn is_its_key(public: &str, phone: &PhoneKey) -> bool {
    phone.public == public
        || PublicKey::from_text(public)
            .is_some_and(|public| (phone.vouched.iter()).any(|word| public.vouched(&phone.renewal(), word)))
}

/// The id servers give the device registered with the key `public`.
fn device_of(public: &str) -> Option<String> {
    Some(PublicKey::from_text(public)?.device_id())
}

/// What an iPhone calls itself as the question shows it: one short line that cannot pass for anything around it.
fn shown_name(name: Option<&str>) -> String {
    let turns =
        |letter: char| matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = (name.unwrap_or_default().chars())
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .filter(|letter| !letter.is_control() && !turns(*letter) && !"„“”\"".contains(*letter))
        .take(NAME)
        .collect();
    match plain.trim() {
        "" => "iPhone".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests;
