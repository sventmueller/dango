//! What a Mac hands the iPhones so that they reach a server the Mac is connected to directly, without a pairing code
//! (E304), in the encrypted field of a record of its own per server. An iPhone leaves its public key in a record of the
//! same type ([`PhoneKey`]); the Mac registers it at each server and hands on where the server is ([`KeyGrant`]), so no
//! secret goes through iCloud (docs/phase-32.md, E466). For an iPhone that left none, and from a server from before
//! that, it hands on a device key the server made ([`Grant`]).
//!
//! Each side passes over a record it cannot read: an iPhone from before key pairs takes neither a [`PhoneKey`] nor a
//! [`KeyGrant`] for a server, since both lack the key it looks for, and a Mac from before them finds no fingerprint in
//! the name of a [`PhoneKey`]'s record.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The record type of a grant; one record per server, named by [`grant_record`].
pub const GRANT_TYPE: &str = "Access";
/// The field holding the [`Grant`] as JSON, only ever in its encrypted twin.
pub const GRANT_FIELD: &str = "grant";
/// The name the server lists the iPhone's device under.
pub const GRANT_DEVICE: &str = "iPhone";

/// How long an iPhone's key counts after it last wrote it, so one that is gone for good is registered nowhere new.
pub const PHONE_KEY_LIFE: Duration = Duration::from_secs(180 * 24 * 60 * 60);

const GRANT_PREFIX: &str = "access-";
const PHONE_PREFIX: &str = "phone-key-";

/// A server the iPhone may reach directly, in the shape the iPhone keeps its paired servers in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// The name the server goes by.
    pub name: String,
    /// Where it is reached, each as `host:port`, of the kinds [`handed_only`] lets through.
    pub addresses: Vec<String>,
    pub credentials: GrantKey,
    /// See [`KeyGrant::prefix`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// The device a server made for the iPhone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantKey {
    pub device: String,
    /// The device's key in hexadecimal.
    pub key: String,
    /// The SHA-256 of the server's certificate in hexadecimal, which the iPhone pins.
    pub fingerprint: String,
}

/// A server that iPhones reach with their own key pairs; nothing in it is a secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyGrant {
    /// The name the Mac gives the server.
    pub name: String,
    /// Where it is reached, each as `host:port`, of the kinds [`handed_only`] lets through.
    pub addresses: Vec<String>,
    /// The SHA-256 of the server's certificate in hexadecimal, which the iPhone pins.
    pub fingerprint: String,
    /// The iPhones it was handed to, which none of them is again, so one the user revoked stays revoked.
    pub phones: Vec<GrantedPhone>,
    /// The device of the [`Grant`] this took the place of, whose key the user's iPhones shared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<String>,
    /// What the server's ids start with, which on the iPhone then belong to this certificate alone; `None` from a Mac
    /// from before this field or where the Mac cannot vouch for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// An iPhone a server was handed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantedPhone {
    /// The iPhone's [`PhoneKey::phone`].
    pub phone: String,
    /// The key the server registered for it; `None` for an iPhone that had paired with the server already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<String>,
}

/// An iPhone's public key for the servers it has not met, as it leaves it for the Macs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneKey {
    /// The iPhone's id, which stays when it renews the key.
    pub phone: String,
    pub public: String,
    /// When the iPhone wrote it, in seconds since 1970.
    pub written: u64,
    /// The fingerprints of the servers it knows and that did not refuse it.
    pub holds: Vec<String>,
    /// The servers that know its device no longer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<RefusedPhone>,
    /// What the iPhone calls itself, for the Mac's question whether it may connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The word of each key the iPhone had before for [`PhoneKey::renewal`], so a Mac that knows one of them takes the
    /// new key without asking the user again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vouched: Vec<String>,
}

/// A server that refused an iPhone: the user revoked its device, or another iPhone with the same [`Grant`] moved that
/// to a key of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedPhone {
    pub fingerprint: String,
    /// The device it was refused as.
    pub device: String,
}

impl PhoneKey {
    /// Whether the iPhone wrote it recently enough to count at `now`, in seconds since 1970.
    pub fn counts(&self, now: u64) -> bool {
        now <= self.written.saturating_add(PHONE_KEY_LIFE.as_secs())
    }

    /// What the iPhone's older keys vouch for: that this iPhone has this key now.
    pub fn renewal(&self) -> String {
        format!("{}\n{}", self.phone, self.public)
    }
}

/// The start of the public key `public` as a person compares it on two screens, long enough that nobody computes a key
/// that starts the same.
pub fn key_mark(public: &str) -> String {
    let hash = public.rsplit(':').next().unwrap_or_default();
    let digits: Vec<char> = hash.chars().take(16).map(|digit| digit.to_ascii_uppercase()).collect();
    let groups: Vec<String> = digits.chunks(4).map(|group| group.iter().collect()).collect();
    groups.join(" ")
}

/// The name of the record with the key of the iPhone `phone`.
pub fn phone_record(phone: &str) -> String {
    format!("{PHONE_PREFIX}{phone}")
}

/// The iPhone whose key the record named `record` holds.
pub fn phone_of_record(record: &str) -> Option<&str> {
    record.strip_prefix(PHONE_PREFIX).filter(|phone| !phone.is_empty())
}

/// Whether `address` belongs to Tailscale's ranges, 100.64.0.0/10 and fd7a:115c:a1e0::/48.
pub fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => matches!(v4.octets(), [100, 64..=127, ..]),
        IpAddr::V6(v6) => matches!(v6.segments(), [0xfd7a, 0x115c, 0xa1e0, ..]),
    }
}

/// Whether `address` is one of a private network, 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 or fd00::/8, and not of the
/// tailnet, whose range is in the last one.
pub fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(v6) => v6.octets()[0] == 0xfd && !is_tailnet(address),
    }
}

/// Whether `host` is a machine's name in a tailnet, such as `mac.tail1234.ts.net`.
pub fn is_tailnet_name(host: &str) -> bool {
    let is_label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let host = host.to_ascii_lowercase();
    (host.strip_suffix(".ts.net")).is_some_and(|rest| rest.split('.').count() == 2 && rest.split('.').all(is_label))
}

/// The ones of `addresses` a hand-over may name, each with its port: names and addresses in the tailnet, and addresses
/// in private networks (E500).
pub fn handed_only(addresses: Vec<String>) -> Vec<String> {
    addresses.into_iter().filter(|address| may_be_handed(address)).collect()
}

fn may_be_handed(address: &str) -> bool {
    if let Ok(address) = address.parse::<SocketAddr>() {
        return is_tailnet(address.ip()) || is_private(address.ip());
    }
    (address.rsplit_once(':')).is_some_and(|(host, port)| port.parse::<u16>().is_ok() && is_tailnet_name(host))
}

/// The name of the grant record of the server with certificate `fingerprint`.
pub fn grant_record(fingerprint: &str) -> String {
    format!("{GRANT_PREFIX}{fingerprint}")
}

/// The fingerprint a grant record's name `record` carries.
pub fn granted_fingerprint(record: &str) -> Option<&str> {
    record
        .strip_prefix(GRANT_PREFIX)
        .filter(|fingerprint| !fingerprint.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grant_record_is_found_again_by_the_fingerprint_it_carries() {
        let record = grant_record("ab12");
        assert_eq!(granted_fingerprint(&record), Some("ab12"));
        assert_eq!(granted_fingerprint("mac-ab12"), None);
        assert_eq!(granted_fingerprint("access-"), None);
    }

    #[test]
    fn a_grant_reads_as_the_iphone_keeps_a_paired_server() {
        let grant = Grant {
            name: "evo-1".into(),
            addresses: vec!["100.64.0.1:7341".into()],
            credentials: GrantKey {
                device: "d1".into(),
                key: "00".into(),
                fingerprint: "ff".into(),
            },
            prefix: None,
        };
        let json = to_value(&grant);
        assert_eq!(json["credentials"]["fingerprint"], "ff");
        assert_eq!(json["addresses"][0], "100.64.0.1:7341");
    }

    fn key_grant() -> KeyGrant {
        KeyGrant {
            name: "evo-1".into(),
            addresses: vec!["100.64.0.1:7341".into()],
            fingerprint: "ff".into(),
            phones: vec![GrantedPhone {
                phone: "p1".into(),
                public: None,
            }],
            shared: None,
            prefix: None,
        }
    }

    fn phone_key() -> PhoneKey {
        PhoneKey {
            phone: "p1".into(),
            public: "k".into(),
            written: 1000,
            holds: vec!["ff".into()],
            refused: Vec::new(),
            name: None,
            vouched: Vec::new(),
        }
    }

    #[test]
    fn readers_from_before_key_pairs_pass_over_the_new_records() {
        assert_eq!(
            granted_fingerprint(&phone_record("p1")),
            None,
            "a Mac sees no grant in it"
        );
        assert_eq!(phone_of_record(&phone_record("p1")), Some("p1"));
        assert_eq!(phone_of_record(&grant_record("ff")), None);
        assert_eq!(crate::from_json::<Grant>(&crate::to_json(&key_grant())), None);
        assert_eq!(crate::from_json::<Grant>(&crate::to_json(&phone_key())), None);
        assert_eq!(
            crate::from_json::<KeyGrant>(&crate::to_json(&key_grant())),
            Some(key_grant())
        );
        assert_eq!(crate::from_json::<KeyGrant>(&crate::to_json(&phone_key())), None);
        assert_eq!(crate::from_json::<PhoneKey>(&crate::to_json(&key_grant())), None);
    }

    /// What an iPhone or a Mac from before a field reads of a record with it, and the other way round.
    #[test]
    fn records_with_and_without_the_newer_fields_read_on_both_sides() {
        let named = KeyGrant {
            prefix: Some("abc.def.0".into()),
            ..key_grant()
        };
        let mut older = serde_json::from_str::<serde_json::Value>(&crate::to_json(&named)).unwrap();
        assert_eq!(older.as_object_mut().unwrap().remove("prefix").unwrap(), "abc.def.0");
        assert_eq!(crate::from_json::<KeyGrant>(&older.to_string()), Some(key_grant()));
        let plain = serde_json::from_str::<serde_json::Value>(&crate::to_json(&key_grant())).unwrap();
        assert_eq!(plain, older, "nothing new where there is none");
        let newer = PhoneKey {
            name: Some("Svens iPhone".into()),
            vouched: vec!["k:s".into()],
            ..phone_key()
        };
        let mut older = serde_json::from_str::<serde_json::Value>(&crate::to_json(&newer)).unwrap();
        for field in ["name", "vouched"] {
            older.as_object_mut().unwrap().remove(field).unwrap();
        }
        assert_eq!(crate::from_json::<PhoneKey>(&older.to_string()), Some(phone_key()));
    }

    #[test]
    fn a_key_is_compared_by_its_start() {
        assert_eq!(key_mark("spki-sha256:3f2a91c0ffee12345678"), "3F2A 91C0 FFEE 1234");
        assert_eq!(key_mark("ab"), "AB");
        assert_eq!(key_mark(""), "");
    }

    #[test]
    fn a_phones_key_counts_until_it_was_not_written_for_half_a_year() {
        let last = 1000 + PHONE_KEY_LIFE.as_secs();
        assert!(phone_key().counts(0) && phone_key().counts(last));
        assert!(!phone_key().counts(last + 1));
    }

    #[test]
    fn a_hand_over_names_the_tailnet_and_private_networks_only() {
        let handed = [
            "mac.tail1234.ts.net:7341",
            "100.64.0.1:7341",
            "[fd7a:115c:a1e0::1]:7341",
            "10.1.2.3:7341",
            "172.31.0.1:7341",
            "192.168.178.20:7341",
            "[fd12:3456::1]:7341",
        ];
        let kept_back = [
            "203.0.113.5:7341",
            "172.32.0.1:7341",
            "127.0.0.1:7341",
            "169.254.1.1:7341",
            "[fe80::1]:7341",
            "[2001:db8::1]:7341",
            "[::ffff:192.168.1.2]:7341",
            "192.168.1.2",
            "100.128.0.1:7341",
            "[::ffff:100.64.0.1]:7341",
            "100.64.0.1.example.com:7341",
            "ts.net:7341",
            "mac.ts.net:7341",
            "mac.tail1234.ts.net",
            "mac.tail1234.ts.net.example.com:7341",
            "a@b.tail1234.ts.net:7341",
            "evil.example.com:7341",
        ];
        let all = handed.iter().chain(&kept_back).map(|address| (*address).to_owned());
        assert_eq!(handed_only(all.collect()), handed);
        assert!(!is_private("fd7a:115c:a1e0::1".parse().unwrap()), "it is the tailnet's");
    }

    fn to_value(grant: &Grant) -> serde_json::Value {
        serde_json::from_str(&crate::to_json(grant)).unwrap()
    }
}
