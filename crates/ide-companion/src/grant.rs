//! What a Mac hands the iPhone so that it reaches a server the Mac is connected to directly, without a pairing code
//! (E304): the server's name, its tailnet addresses and a device key the Mac had it make, in the encrypted field of a
//! record of its own per server.

use serde::{Deserialize, Serialize};

/// The record type of a grant; one record per server, named by [`grant_record`].
pub const GRANT_TYPE: &str = "Access";
/// The field holding the [`Grant`] as JSON, only ever in its encrypted twin.
pub const GRANT_FIELD: &str = "grant";
/// The name the server lists the iPhone's device under.
pub const GRANT_DEVICE: &str = "iPhone";

const GRANT_PREFIX: &str = "access-";

/// A server the iPhone may reach directly, in the shape the iPhone keeps its paired servers in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// The name the server goes by.
    pub name: String,
    /// Where it listens in the tailnet, each as `address:port`.
    pub addresses: Vec<String>,
    pub credentials: GrantKey,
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
        };
        let json = to_value(&grant);
        assert_eq!(json["credentials"]["fingerprint"], "ff");
        assert_eq!(json["addresses"][0], "100.64.0.1:7341");
    }

    fn to_value(grant: &Grant) -> serde_json::Value {
        serde_json::from_str(&crate::to_json(grant)).unwrap()
    }
}
