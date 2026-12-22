//! Who this iPhone is to servers it has not met (docs/phase-32.md, E466): an id and a key pair whose public half it
//! leaves in iCloud, where the user's Macs take it to register the iPhone at their servers.

use std::io;

use ide_companion::{KeyGrant, PhoneKey, RefusedPhone};
use ide_wire_net::keys::RENEWAL;
use ide_wire_net::{Credentials, Fingerprint, KeyPair, PublicKey};
use serde::{Deserialize, Serialize};

use super::Server;

/// How old the notice in iCloud gets before the iPhone writes it anew, well within [`ide_companion::PHONE_KEY_LIFE`].
const NOTICE: u64 = 30 * 24 * 60 * 60;

/// This iPhone's id and its key pairs, in its keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Identity {
    id: String,
    /// The newest one first, which the notice names; the others are kept for what a Mac does with an older notice.
    pairs: Vec<Made>,
}

/// How this iPhone stands with the user's Macs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Standing {
    /// The start of its key, by which the user tells it from another when a Mac asks.
    pub(crate) mark: String,
    /// A Mac handed on a server it did not let this iPhone into yet.
    pub(crate) waits: bool,
}

/// A key pair and when it was made, in seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Made {
    key: KeyPair,
    made: u64,
}

impl Identity {
    pub(crate) fn new(now: u64) -> io::Result<Identity> {
        Ok(Identity {
            id: ide_wire_net::opening::new_device_id()?,
            pairs: vec![Made::new(now)?],
        })
    }

    /// This with a new key pair where the newest is due for one at `now`, `None` while it is not. It is also where a
    /// server refused the newest, as one of the devices `refused`: a server this iPhone gets back into lists it anew,
    /// which only another key tells from the old place.
    pub(crate) fn renewed(&self, now: u64, refused: &[String]) -> io::Result<Option<Identity>> {
        let newest = self.pairs.iter().map(|pair| pair.made).max();
        let is_refused = (self.pairs.first()).is_some_and(|pair| refused.contains(&pair.key.public().device_id()));
        if !is_refused && newest.is_some_and(|made| now <= made.saturating_add(RENEWAL.as_secs())) {
            return Ok(None);
        }
        let used = RENEWAL.as_secs() + ide_companion::PHONE_KEY_LIFE.as_secs();
        let older = (self.pairs.iter())
            .filter(|pair| now <= pair.made.saturating_add(used))
            .cloned();
        Ok(Some(Identity {
            id: self.id.clone(),
            pairs: std::iter::once(Made::new(now)?).chain(older).collect(),
        }))
    }

    /// The credentials for the server with the certificate `fingerprint`, where `phones` names this iPhone with a key of
    /// its own.
    pub(super) fn granted(
        &self,
        phones: &[ide_companion::GrantedPhone],
        fingerprint: Fingerprint,
    ) -> Option<Credentials> {
        let mine = phones.iter().find(|phone| phone.phone == self.id)?;
        let public = PublicKey::from_text(mine.public.as_deref()?)?;
        let pair = self.pairs.iter().find(|pair| pair.key.public() == public)?;
        Some(Credentials::of_pair(pair.key.clone(), pair.made, fingerprint))
    }

    /// How this iPhone stands by `grants`, the texts of the records in iCloud, with its `servers`.
    pub(super) fn standing(&self, grants: &[&str], servers: &[Server]) -> Option<Standing> {
        let is_let_in = |grant: &KeyGrant| {
            grant.phones.iter().any(|phone| phone.phone == self.id)
                || (servers.iter()).any(|server| server.fingerprint().to_hex() == grant.fingerprint)
        };
        let waits = (grants.iter())
            .filter_map(|grant| ide_companion::from_json::<KeyGrant>(grant))
            .any(|grant| !ide_companion::handed_only(grant.addresses.clone()).is_empty() && !is_let_in(&grant));
        Some(Standing {
            mark: ide_companion::key_mark(&self.pairs.first()?.key.public().to_text()),
            waits,
        })
    }

    /// What the iPhone, which calls itself `name`, leaves in iCloud, with its `servers` and those that `refused` it.
    pub(crate) fn notice(&self, name: &str, servers: &[Server], refused: &[Fingerprint], now: u64) -> Option<PhoneKey> {
        let (refused, holds): (Vec<&Server>, Vec<&Server>) =
            (servers.iter()).partition(|server| refused.contains(&server.credentials.fingerprint));
        let (newest, older) = self.pairs.split_first()?;
        let mut notice = PhoneKey {
            phone: self.id.clone(),
            public: newest.key.public().to_text(),
            written: now,
            holds: (holds.iter())
                .map(|server| server.credentials.fingerprint.to_hex())
                .collect(),
            refused: (refused.iter())
                .map(|server| RefusedPhone {
                    fingerprint: server.credentials.fingerprint.to_hex(),
                    device: server.credentials.device.clone(),
                })
                .collect(),
            name: Some(name.to_owned()),
            vouched: Vec::new(),
        };
        let renewal = notice.renewal();
        notice.vouched = older.iter().filter_map(|pair| pair.key.vouch(&renewal)).collect();
        Some(notice)
    }

    pub(crate) fn record(&self) -> String {
        ide_companion::phone_record(&self.id)
    }
}

impl Made {
    fn new(made: u64) -> io::Result<Made> {
        Ok(Made {
            key: KeyPair::new()?,
            made,
        })
    }
}

/// Whether `notice` is to be written in place of `there`, what iCloud holds now.
pub(crate) fn is_news(notice: &PhoneKey, there: Option<&PhoneKey>) -> bool {
    there.is_none_or(|there| {
        let same = PhoneKey {
            written: there.written,
            ..notice.clone()
        };
        same != *there || notice.written > there.written.saturating_add(NOTICE)
    })
}

#[cfg(test)]
mod tests {
    use ide_companion::GrantedPhone;
    use ide_wire_net::{Key, Secret};

    use super::*;

    const FINGERPRINT: Fingerprint = Fingerprint([1; 32]);

    fn named(identity: &Identity, public: Option<String>) -> [GrantedPhone; 1] {
        [GrantedPhone {
            phone: identity.id.clone(),
            public,
        }]
    }

    fn public(identity: &Identity) -> String {
        identity.notice("iPhone", &[], &[], 0).unwrap().public
    }

    #[test]
    fn a_renewed_iphone_keeps_its_id_and_the_key_a_mac_may_still_register() {
        let first = Identity::new(1000).unwrap();
        let due = 1000 + RENEWAL.as_secs() + 1;
        assert_eq!(first.renewed(due - 1, &[]).unwrap(), None);
        let second = first.renewed(due, &[]).unwrap().unwrap();
        assert_eq!(second.record(), first.record());
        assert_ne!(public(&second), public(&first));
        for key in [public(&first), public(&second)] {
            let granted = second.granted(&named(&second, Some(key.clone())), FINGERPRINT).unwrap();
            assert!(matches!(&granted.key, Secret::Pair(pair) if pair.public().to_text() == key));
        }
        let late = due + 2 * RENEWAL.as_secs() + ide_companion::PHONE_KEY_LIFE.as_secs();
        let third = second.renewed(late, &[]).unwrap().unwrap();
        assert_eq!(third.pairs.len(), 1, "a key nobody registers any more is let go");
    }

    #[test]
    fn a_renewed_key_comes_with_the_word_of_the_ones_before() {
        let first = Identity::new(1000).unwrap();
        assert!(first.notice("iPhone", &[], &[], 1).unwrap().vouched.is_empty());
        let second = first.renewed(1000 + RENEWAL.as_secs() + 1, &[]).unwrap().unwrap();
        let notice = second.notice("iPhone", &[], &[], 1).unwrap();
        let before = PublicKey::from_text(&public(&first)).unwrap();
        assert!(before.vouched(&notice.renewal(), &notice.vouched[0]));
        assert_eq!(
            second.notice("iPhone", &[], &[], 1).unwrap(),
            notice,
            "the same word each time"
        );
    }

    #[test]
    fn a_server_that_refused_the_newest_key_gets_another_one_to_let_in() {
        let first = Identity::new(1000).unwrap();
        let device = first.pairs[0].key.public().device_id();
        assert_eq!(first.renewed(1001, &["elsewhere".into()]).unwrap(), None);
        let second = first.renewed(1001, std::slice::from_ref(&device)).unwrap().unwrap();
        assert_ne!(public(&second), public(&first));
        assert_eq!(second.renewed(1002, &[device]).unwrap(), None, "once per refusal");
    }

    #[test]
    fn an_iphone_waits_while_a_mac_hands_on_a_server_without_naming_it() {
        let mine = Identity::new(1).unwrap();
        let grant = |address: &str, phones: &[GrantedPhone]| {
            ide_companion::to_json(&KeyGrant {
                name: "Studio".into(),
                addresses: vec![address.into()],
                fingerprint: FINGERPRINT.to_hex(),
                phones: phones.to_vec(),
                shared: None,
                prefix: None,
            })
        };
        let waits = |grant: &str, servers: &[Server]| mine.standing(&[grant], servers).unwrap().waits;
        let tailnet = "100.64.0.1:7341";
        assert!(waits(&grant(tailnet, &[]), &[]));
        assert!(!waits(&grant(tailnet, &named(&mine, None)), &[]));
        assert!(waits(&grant("192.168.1.2:7341", &[]), &[]), "in the same network");
        assert!(!waits(&grant("203.0.113.5:7341", &[]), &[]), "no server it could reach");
        let held = Server {
            name: "Studio".into(),
            addresses: Vec::new(),
            credentials: Credentials::shared("d".into(), Key([9; 32]), FINGERPRINT),
            prefix: None,
        };
        assert!(!waits(&grant(tailnet, &[]), &[held]));
        assert_eq!(
            mine.standing(&[], &[]).unwrap().mark,
            ide_companion::key_mark(&public(&mine))
        );
    }

    #[test]
    fn only_a_grant_that_names_this_iphone_with_its_key_is_for_it() {
        let (mine, other) = (Identity::new(1).unwrap(), Identity::new(1).unwrap());
        assert!(
            mine.granted(&named(&other, Some(public(&other))), FINGERPRINT)
                .is_none()
        );
        assert!(mine.granted(&named(&mine, Some(public(&other))), FINGERPRINT).is_none());
        assert!(mine.granted(&named(&mine, None), FINGERPRINT).is_none());
        assert!(mine.granted(&named(&mine, Some(public(&mine))), FINGERPRINT).is_some());
    }

    #[test]
    fn the_notice_tells_what_it_holds_and_what_refused_it_and_nothing_secret() {
        let identity = Identity::new(1).unwrap();
        let server = |mark: u8| Server {
            name: "box".into(),
            addresses: Vec::new(),
            credentials: Credentials::shared(format!("d{mark}"), Key([9; 32]), Fingerprint([mark; 32])),
            prefix: None,
        };
        let notice = identity
            .notice("iPhone", &[server(1), server(2)], &[Fingerprint([2; 32])], 5)
            .unwrap();
        assert_eq!(notice.holds, ["01".repeat(32)]);
        assert_eq!(notice.refused[0].fingerprint, "02".repeat(32));
        assert_eq!(notice.refused[0].device, "d2");
        let text = ide_companion::to_json(&notice);
        let kept = serde_json::to_value(&identity).unwrap();
        let secret = kept["pairs"][0]["key"].as_str().unwrap();
        assert!(!text.contains(secret) && !text.contains(&"09".repeat(32)));
    }

    #[test]
    fn a_notice_is_written_when_it_says_something_new_or_grew_old() {
        let notice = Identity::new(1).unwrap().notice("iPhone", &[], &[], 1000).unwrap();
        assert!(is_news(&notice, None));
        let later = |written| PhoneKey {
            written,
            ..notice.clone()
        };
        assert!(!is_news(&later(1000 + NOTICE), Some(&notice)));
        assert!(is_news(&later(1001 + NOTICE), Some(&notice)));
        let holds = PhoneKey {
            holds: vec!["ff".into()],
            ..notice.clone()
        };
        assert!(is_news(&holds, Some(&notice)));
    }
}
