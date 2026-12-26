use ide_companion::{GrantKey, GrantedPhone, to_json};
use ide_wire_net::{KeyPair, Secret};

use super::*;

const TAILNET: &str = "100.64.0.1:7341";

fn fingerprint(mark: u8) -> Fingerprint {
    Fingerprint([mark; 32])
}

fn grant(name: &str, mark: u8, addresses: &[&str]) -> String {
    to_json(&Grant {
        name: name.into(),
        addresses: addresses.iter().map(|&address| address.to_owned()).collect(),
        credentials: GrantKey {
            device: "d".into(),
            key: "11".repeat(32),
            fingerprint: fingerprint(mark).to_hex(),
        },
        prefix: None,
    })
}

/// A grant of the server `mark` that names `identity` with the key it shows in iCloud.
fn key_grant(identity: &Identity, mark: u8) -> String {
    let notice = identity.notice("iPhone", &[], &[], 1).unwrap();
    to_json(&KeyGrant {
        name: "evo-1".into(),
        addresses: vec![TAILNET.into(), "203.0.113.5:7341".into()],
        fingerprint: fingerprint(mark).to_hex(),
        phones: vec![GrantedPhone {
            phone: notice.phone,
            public: Some(notice.public),
        }],
        shared: None,
        prefix: None,
    })
}

fn server(name: &str, mark: u8, address: &str) -> Server {
    Server {
        name: name.into(),
        addresses: vec![address.into()],
        credentials: Credentials::shared("d".into(), Key([0; 32]), fingerprint(mark)),
        prefix: None,
    }
}

fn identity() -> Identity {
    Identity::new(1).unwrap()
}

#[test]
fn a_server_of_the_same_name_stands_beside_the_known_one() {
    let identity = identity();
    let first = grant("evo-1", 1, &[TAILNET]);
    let servers = with_grants(&[], &[&first, "not a grant"], &identity, &[]).expect("a new server");
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].addresses, [TAILNET]);
    assert_eq!(with_grants(&servers, &[&first], &identity, &[]), None, "known already");
    let both = with_grants(&servers, &[&grant("evo-1", 2, &["100.64.0.2:7341"])], &identity, &[]).unwrap();
    assert_eq!(both.len(), 2);
    assert_eq!(both[0], servers[0], "the known one stays as it was");
    assert_eq!(title(&both[0], &both), "evo-1 (100.64.0.1:7341)");
    assert_eq!(title(&both[1], &both), "evo-1 (100.64.0.2:7341)");
    assert_eq!(title(&servers[0], &servers), "evo-1");
    let mut same = both.clone();
    same[1].addresses = vec![TAILNET.into()];
    assert_eq!(title(&same[0], &same), "evo-1 (01010101)");
    assert_eq!(title(&same[1], &same), "evo-1 (02020202)");
}

#[test]
fn a_grant_leads_into_the_tailnet_and_private_networks_only() {
    let identity = identity();
    let spoofed = grant("evo-1", 1, &["203.0.113.5:7341", "evil.example.com:7341", TAILNET]);
    let servers = with_grants(&[], &[&spoofed], &identity, &[]).unwrap();
    assert_eq!(servers[0].addresses, [TAILNET]);
    let nowhere = grant("evo-1", 1, &["203.0.113.5:7341"]);
    assert_eq!(with_grants(&[], &[&nowhere], &identity, &[]), None);
    let home = ["mac.tail1.ts.net:7341", TAILNET, "192.168.1.5:7341"];
    let servers = with_grants(&[], &[&grant("evo-1", 1, &home)], &identity, &[]).unwrap();
    assert_eq!(servers[0].addresses, home);
}

#[test]
fn a_known_server_takes_over_where_a_mac_says_it_is() {
    let identity = identity();
    let mut known = server("evo-1", 1, "192.168.1.5:7341");
    known.addresses.push("box.example.com:7341".into());
    let moved = grant("evo-1", 1, &[TAILNET, "192.168.1.9:7341"]);
    let servers = with_grants(&[known], &[&moved], &identity, &[]).unwrap();
    assert_eq!(
        servers[0].addresses,
        [TAILNET, "192.168.1.9:7341", "box.example.com:7341"],
        "the name only the user can have given stays"
    );
    assert_eq!(with_grants(&servers, &[&moved], &identity, &[]), None);
    assert_eq!(with_grants(&servers, &[&grant("evo-1", 1, &[])], &identity, &[]), None);
}

#[test]
fn a_grant_for_this_iphones_key_brings_its_own_pair_and_one_for_another_nothing() {
    let (mine, other) = (identity(), identity());
    let servers = with_grants(&[], &[&key_grant(&mine, 1)], &mine, &[]).unwrap();
    assert!(matches!(servers[0].credentials.key, Secret::Pair(_)));
    assert_eq!(servers[0].addresses, [TAILNET]);
    assert_eq!(with_grants(&[], &[&key_grant(&other, 1)], &mine, &[]), None);
    let notice = to_json(&other.notice("iPhone", &[], &[], 1).unwrap());
    assert_eq!(
        with_grants(&[], &[&notice], &mine, &[]),
        None,
        "another iPhone's key is no server"
    );
}

#[test]
fn a_new_registration_replaces_the_key_only_where_the_server_refused_the_old_one() {
    let mine = identity();
    let known = [server("evo-1", 1, TAILNET)];
    let granted = key_grant(&mine, 1);
    assert_eq!(
        with_grants(&known, &[&granted], &mine, &[]),
        None,
        "its key still works"
    );
    assert_eq!(with_grants(&known, &[&granted], &mine, &[fingerprint(2)]), None);
    let refused = [fingerprint(1)];
    let renewed = with_grants(&known, &[&granted], &mine, &refused).unwrap();
    assert!(matches!(renewed[0].credentials.key, Secret::Pair(_)));
    assert_eq!(
        with_grants(&renewed, &[&granted], &mine, &refused),
        None,
        "refused again, the same grant changes nothing"
    );
}

#[test]
fn a_prefix_stays_with_the_server_that_had_it_first() {
    let servers = [server("a", 1, TAILNET), server("b", 2, "100.64.0.2:7341")];
    assert!(
        may_answer_as([].into_iter(), &servers[1], "100.64.0.2:7341"),
        "nobody has it"
    );
    let servers = with_prefix(&servers, fingerprint(1), "p").unwrap();
    assert_eq!(with_prefix(&servers, fingerprint(1), "p"), None, "known");
    let holder = || std::iter::once(&servers[0]);
    assert!(may_answer_as(holder(), &servers[0], "100.64.0.9:7341"));
    assert!(
        !may_answer_as(holder(), &servers[1], "100.64.0.2:7341"),
        "what a server says of itself gives it no other one's route"
    );
    assert!(
        may_answer_as(holder(), &servers[1], TAILNET),
        "the same machine with a new certificate"
    );
    let moved = with_prefix(&servers, fingerprint(2), "p").unwrap();
    assert_eq!(
        (moved[0].prefix.as_deref(), moved[1].prefix.as_deref()),
        (None, Some("p"))
    );
}

#[test]
fn credentials_change_only_from_those_that_are_kept() {
    let servers = [server("a", 1, TAILNET)];
    let before = servers[0].credentials.clone();
    let after = Credentials::of_pair(KeyPair::new().unwrap(), 1, fingerprint(1));
    let changed = with_credentials(&servers, &before, &after).unwrap();
    assert_eq!(changed[0].credentials, after);
    assert_eq!(with_credentials(&changed, &before, &after), None);
}

#[test]
fn pairing_a_known_server_again_keeps_one_of_it() {
    let servers = with_prefix(&[server("a", 1, TAILNET)], fingerprint(1), "p").unwrap();
    let again = server("a", 1, "100.64.0.9:7341");
    let paired = with_server(&servers, &again);
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].addresses, again.addresses);
    assert_eq!(paired[0].prefix.as_deref(), Some("p"));
    assert_eq!(
        with_server(&servers, &server("a", 2, TAILNET)).len(),
        2,
        "the same name is no identity"
    );
}

#[test]
fn the_list_from_before_prefixes_and_key_pairs_still_reads() {
    let text = format!(
        r#"[{{"name":"a","addresses":["{TAILNET}"],"credentials":{{"device":"d","key":"{}","fingerprint":"{}"}}}}]"#,
        "00".repeat(32),
        "01".repeat(32)
    );
    let servers: Vec<Server> = serde_json::from_str(&text).unwrap();
    assert_eq!(servers, [server("a", 1, TAILNET)]);
}

#[test]
fn the_sheet_says_what_still_keeps_the_iphone_out() {
    let plain = explanation(None, None);
    let standing = |waits: bool| Standing {
        mark: "ab12".into(),
        waits,
    };
    let admitted = explanation(Some(&standing(false)), None);
    assert!(admitted.starts_with(&plain) && admitted.ends_with("ab12"));
    let waiting = explanation(Some(&standing(true)), None);
    assert!(waiting.len() > admitted.len() && waiting.ends_with("ab12"));
    let unread = explanation(None, Some(Missing::Unread(&io::Error::other("keychain status -25308"))));
    assert!(
        unread.contains("-25308"),
        "servers that cannot be read must not look unpaired"
    );
    let lost = explanation(Some(&standing(false)), Some(Missing::Lost));
    assert!(lost.contains(pairings_lost()) && lost.ends_with("ab12"));
}

#[test]
fn forgetting_a_server_keeps_its_namesakes() {
    let identity = Identity::new(1).unwrap();
    let (a, b) = (grant("evo-1", 1, &[TAILNET]), grant("evo-1", 2, &[TAILNET]));
    let both = with_grants(&[], &[&a, &b], &identity, &[]).unwrap();
    let left = without(&both, fingerprint(1));
    assert_eq!(left, both[1..]);
    assert_eq!(without(&left, fingerprint(1)), left);
}
