use ide_companion::{GrantKey, RefusedPhone, phone_record};

use ide_server::grant::Allowed;

use super::*;

const TAILNET: &str = "100.64.0.1:7341";
const NOW: u64 = 1_000_000_000;

fn own(fingerprint: &str, proven: bool) -> Own {
    Own {
        name: "dev@kiri".into(),
        fingerprint: fingerprint.into(),
        proven,
        here: false,
        prefix: None,
        devices: Vec::new(),
    }
}

fn phone(id: &str) -> PhoneKey {
    PhoneKey {
        phone: id.into(),
        public: format!("k-{id}"),
        written: NOW,
        holds: Vec::new(),
        refused: Vec::new(),
        name: None,
        vouched: Vec::new(),
    }
}

fn refused(id: &str, device: &str) -> PhoneKey {
    PhoneKey {
        refused: vec![RefusedPhone {
            fingerprint: "ff".into(),
            device: device.into(),
        }],
        ..phone(id)
    }
}

fn shared_grant(fingerprint: &str, address: &str) -> Grant {
    Grant {
        name: "what it calls itself".into(),
        addresses: vec![address.into()],
        credentials: GrantKey {
            device: "d-1".into(),
            key: "secret".into(),
            fingerprint: fingerprint.into(),
        },
        prefix: None,
    }
}

fn reachable(addresses: &[&str], enrolled: &[&str]) -> Reachable {
    Reachable {
        addresses: addresses.iter().map(|&address| address.to_owned()).collect(),
        fingerprint: "ff".into(),
        enrolled: enrolled.iter().map(|&public| public.to_owned()).collect(),
        lapsed: Vec::new(),
        revoked: Vec::new(),
    }
}

fn found(phones: Vec<PhoneKey>, grant: Option<Handed>) -> Found {
    Found {
        phones,
        grants: grant.map(|grant| ("ff".to_owned(), grant)).into_iter().collect(),
    }
}

fn listed(id: &str, enrolled: bool) -> GrantedPhone {
    GrantedPhone {
        phone: id.into(),
        public: enrolled.then(|| format!("k-{id}")),
    }
}

fn keys(phones: Vec<GrantedPhone>, shared: Option<&str>) -> Handed {
    Handed::Keys(KeyGrant {
        name: "dev@kiri".into(),
        addresses: vec![TAILNET.into()],
        fingerprint: "ff".into(),
        phones,
        shared: shared.map(str::to_owned),
        prefix: None,
    })
}

/// Phones the user let in, with the keys [`phone`] gives them.
fn allowed(ids: &[&str]) -> Phones {
    let mut phones = Phones::default();
    for id in ids {
        phones.answer(&Asked::of(&phone(id)), true, NOW);
    }
    phones
}

/// What the plan for `found` wants at a server, and the iPhones asked about.
fn planned(found: &Found, phones: &Phones) -> (Option<Enroll>, Vec<String>) {
    let plan = plan(found, phones, &own("ff", true), NOW);
    let enroll = plan.wanted.map(|enroll| Enroll {
        allowed: Vec::new(),
        ..enroll
    });
    (enroll, plan.ask.into_iter().map(|asked| asked.phone).collect())
}

/// The iPhones the record names after the plan for `found` was carried out and the server registered `enrolled`.
fn handed(found: &Found, phones: &Phones, enrolled: &[&str]) -> Vec<GrantedPhone> {
    let own = own("ff", true);
    let mut after = found.clone();
    after.retire(&[&own]);
    let plan = plan(&after, phones, &own, NOW);
    let made = plan.wanted.is_some().then(|| reachable(&[TAILNET], enrolled));
    take_in(&mut after, &own, &plan, made).unwrap();
    for (_, text) in after.changes(&found.grants) {
        assert!(!text.contains("secret"), "no key is handed on");
    }
    after.grant("ff").unwrap().phones().to_vec()
}

fn enroll(publics: &[&str]) -> Option<Enroll> {
    Some(Enroll {
        enroll: publics.iter().map(|&public| public.to_owned()).collect(),
        ..Enroll::default()
    })
}

#[test]
fn an_iphone_nobody_knows_is_asked_about_and_registered_nowhere_until_the_user_says_yes() {
    let new = found(vec![phone("a")], Some(keys(Vec::new(), None)));
    assert_eq!(planned(&new, &Phones::default()), (None, vec!["a".into()]));
    let mut phones = Phones::default();
    phones.answer(&Asked::of(&phone("a")), false, NOW);
    assert_eq!(planned(&new, &phones), (None, Vec::new()), "asked once");
    phones.allow("a", NOW);
    assert_eq!(planned(&new, &phones), (enroll(&["k-a"]), Vec::new()));
    let nothing = found(vec![phone("a")], None);
    assert_eq!(
        planned(&nothing, &Phones::default()),
        (enroll(&[]), vec!["a".into()]),
        "where the server is gets known, the iPhone does not"
    );
    assert!(handed(&nothing, &Phones::default(), &[]).is_empty());
    let other_key = PhoneKey {
        public: "k-other".into(),
        ..phone("a")
    };
    let (asked, ask) = planned(&found(vec![other_key], Some(keys(Vec::new(), None))), &phones);
    assert_eq!(
        (asked, ask),
        (None, vec!["a".into()]),
        "the id with another key is not it"
    );
}

#[test]
fn an_iphone_with_a_key_is_registered_once_and_never_again() {
    let phones = allowed(&["a", "b"]);
    let first = found(vec![phone("a")], None);
    assert_eq!(planned(&first, &phones), (enroll(&["k-a"]), Vec::new()));
    let names = handed(&first, &phones, &["k-a"]);
    assert_eq!(names, [listed("a", true)]);
    let after = found(vec![phone("a")], Some(keys(names.clone(), None)));
    assert_eq!(planned(&after, &phones), (None, Vec::new()));
    let second = found(vec![phone("a"), phone("b")], Some(keys(names, None)));
    assert_eq!(planned(&second, &phones), (enroll(&["k-b"]), Vec::new()));
    assert_eq!(
        handed(&second, &phones, &["k-b"]),
        [listed("a", true), listed("b", true)]
    );
}

/// An iPhone with a key that servers can tell the device of, which says it was refused as `claimed`.
fn keyed(id: &str, public: &ide_server::net::PublicKey, claimed: Option<&str>) -> PhoneKey {
    let there = claimed.map(|device| refused(id, device));
    PhoneKey {
        public: public.to_text(),
        ..there.unwrap_or_else(|| phone(id))
    }
}

/// What the server `ff` made of a plan: `enrolled` public keys, and those it says the user `revoked`.
fn answer(enrolled: &[&str], revoked: &[&str]) -> Reachable {
    Reachable {
        revoked: revoked.iter().map(|&public| public.to_owned()).collect(),
        ..reachable(&[TAILNET], enrolled)
    }
}

#[test]
fn an_iphone_that_had_access_gets_it_again_only_as_the_device_this_mac_knows() {
    let public = ide_server::net::KeyPair::new().unwrap().public();
    let mine = keyed("a", &public, Some("claimed"));
    let mut phones = Phones::default();
    phones.answer(&Asked::of(&mine), true, NOW);
    let first = found(vec![mine.clone()], Some(keys(Vec::new(), None)));
    assert_eq!(planned(&first, &phones).0, enroll(&[&mine.public]), "a new yes");
    phones.note(&first, &[("ff".into(), mine.public.clone())]);
    let lapsed = Some(Enroll {
        lapsed: vec![Lapsed {
            device: public.device_id(),
            public: mine.public.clone(),
        }],
        ..Enroll::default()
    });
    assert_eq!(planned(&first, &phones).0, lapsed, "not as the one it claims");
    let silent = found(vec![keyed("a", &public, None)], Some(keys(Vec::new(), None)));
    assert_eq!(
        planned(&silent, &phones).0,
        lapsed,
        "taking itself out of the record does not make it new"
    );
    let plan = plan(&first, &phones, &own("ff", true), NOW);
    let Some(asked) = &plan.wanted else {
        panic!("nothing wanted")
    };
    let told = Allowed {
        public: mine.public.clone(),
        devices: vec![public.device_id(), "claimed".into()],
        at_ms: NOW * 1000,
    };
    assert_eq!(asked.allowed, [told]);
    assert_eq!(plan.answered(None), Answered::default(), "nothing is known yet");
    assert_eq!(plan.answered(Some(&answer(&[&mine.public], &[]))), Answered::default());
    let gone = plan.answered(Some(&answer(&[], &[&mine.public])));
    assert_eq!(gone.withdrawn, [("a".to_owned(), NOW)]);
    assert!(gone.ask.is_empty(), "the user took it, nobody asks about it");
    let mut after = first.clone();
    take_in(&mut after, &own("ff", true), &plan, Some(answer(&[], &[&mine.public]))).unwrap();
    assert!(after.grant("ff").unwrap().phones().is_empty());
}

#[test]
fn an_iphone_nobody_knows_that_was_refused_is_asked_about_unless_it_was_revoked() {
    let there = found(vec![refused("a", "d-a")], Some(keys(vec![listed("a", true)], None)));
    let plan = plan(&there, &Phones::default(), &own("ff", true), NOW);
    let Some(asked) = &plan.wanted else {
        panic!("the server is not asked")
    };
    assert!(asked.enroll.is_empty() && asked.lapsed.is_empty() && asked.again.is_none());
    assert_eq!(asked.allowed[0].devices, ["d-a"]);
    let who = vec![Asked::of(&phone("a"))];
    let unknown = plan.answered(Some(&answer(&[], &[])));
    assert_eq!((unknown.ask, unknown.list), (who.clone(), Vec::new()));
    let revoked = plan.answered(Some(&answer(&[], &["k-a"])));
    assert_eq!((revoked.ask, revoked.list), (Vec::new(), who));
}

#[test]
fn a_shared_key_leaves_icloud_as_soon_as_an_iphone_with_a_key_holds_the_server() {
    let legacy = || Some(Handed::Shared(shared_grant("ff", TAILNET)));
    let holds = PhoneKey {
        holds: vec!["ff".into()],
        ..phone("a")
    };
    let mut held = found(vec![holds.clone()], legacy());
    held.retire(&[]);
    let retired = Handed::Keys(KeyGrant {
        name: "what it calls itself".into(),
        addresses: vec![TAILNET.into()],
        fingerprint: "ff".into(),
        phones: vec![listed("a", false)],
        shared: Some("d-1".into()),
        prefix: None,
    });
    assert_eq!(held.grant("ff"), Some(&retired), "with no server in reach");
    assert_eq!(held.changes(&found(Vec::new(), legacy()).grants).len(), 1);
    assert_eq!(
        planned(&held, &Phones::default()),
        (None, Vec::new()),
        "it has what it needs"
    );

    let mut waits = found(vec![phone("a")], legacy());
    waits.retire(&[]);
    assert_eq!(waits.grant("ff"), legacy().as_ref(), "it may still need it");
    waits.retire(&[&own("ff", true)]);
    assert!(
        matches!(waits.grant("ff"), Some(Handed::Keys(_))),
        "the server takes its key instead"
    );
    let mut old = found(Vec::new(), legacy());
    old.retire(&[&own("ff", true)]);
    assert_eq!(old.grant("ff"), legacy().as_ref(), "no iPhone has a key yet");
}

#[test]
fn an_iphone_whose_shared_device_another_one_moved_gets_its_own_unless_that_was_revoked() {
    let there = || Some(keys(vec![listed("a", false), listed("b", false)], Some("d-1")));
    let moved = found(vec![refused("b", "d-1")], there());
    let again = Some(Enroll {
        again: Some(Again {
            shared: "d-1".into(),
            enroll: vec!["k-b".into()],
        }),
        ..Enroll::default()
    });
    let mut before_this_mac = Phones::default();
    before_this_mac.first_look(&found(Vec::new(), there()), &[], NOW);
    assert_eq!(
        planned(&moved, &before_this_mac),
        (again.clone(), Vec::new()),
        "in use before anyone kept which iPhones there are"
    );
    assert_eq!(planned(&moved, &Phones::default()), (None, vec!["b".into()]));
    let mut phones = allowed(&["b"]);
    assert_eq!(planned(&moved, &phones), (enroll(&["k-b"]), Vec::new()), "a new yes");
    let holds = PhoneKey {
        holds: vec!["ff".into()],
        ..phone("b")
    };
    phones.note(&found(vec![holds], there()), &[]);
    assert_eq!(planned(&moved, &phones), (again, Vec::new()));
    assert_eq!(
        handed(&moved, &phones, &["k-b"]),
        [listed("a", false), listed("b", true)]
    );
    assert_eq!(
        handed(&moved, &phones, &[]),
        [listed("a", false), listed("b", false)],
        "revoked there"
    );
}

#[test]
fn without_an_iphone_that_left_a_key_nothing_is_handed_on() {
    let elsewhere = Found {
        phones: Vec::new(),
        grants: vec![("aa".into(), Handed::Shared(shared_grant("aa", TAILNET)))],
    };
    let mut before = Phones::default();
    before.first_look(&elsewhere, &[], NOW);
    assert_eq!(
        plan(&elsewhere, &before, &own("ff", true), NOW),
        Plan::default(),
        "whoever reads iCloud would get in with a key it carries"
    );
}

#[test]
fn a_host_hands_on_only_the_server_the_mac_is_connected_to_under_the_macs_name() {
    let nothing = found(vec![phone("a")], None);
    let here = own("ff", false);
    let plan = plan(&nothing, &allowed(&["a"]), &here, NOW);
    let taken = |own: &Own, made: Reachable| {
        let mut after = nothing.clone();
        take_in(&mut after, own, &plan, Some(made)).map(|()| after.grant("ff").cloned())
    };
    let spoofed = reachable(&["203.0.113.5:7341", "evil.example.com:7341", TAILNET], &["k-a"]);
    let Ok(Some(Handed::Keys(grant))) = taken(&here, spoofed) else {
        panic!("not handed on")
    };
    assert_eq!(
        (grant.name.as_str(), grant.addresses.as_slice()),
        ("dev@kiri", &[TAILNET.to_owned()][..])
    );
    assert!(taken(&here, reachable(&["203.0.113.5:7341"], &[])).is_err());
    assert!(taken(&own("aa", true), reachable(&[TAILNET], &[])).is_err());
}

#[test]
fn a_server_handed_on_before_moves_only_where_it_proved_its_certificate() {
    let known = found(vec![phone("b")], Some(keys(vec![listed("a", true)], None)));
    let said = own("ff", false);
    let plan = plan(&known, &allowed(&["b"]), &said, NOW);
    let taken =
        |own: &Own, addresses: &[&str]| take_in(&mut known.clone(), own, &plan, Some(reachable(addresses, &["k-b"])));
    let elsewhere = "100.64.0.9:7341";
    assert!(taken(&said, &[elsewhere]).is_err(), "another host claims to be it");
    assert!(taken(&own("ff", true), &[elsewhere]).is_ok());
    assert!(taken(&said, &[elsewhere, TAILNET]).is_ok());
}

#[test]
fn a_server_handed_on_is_asked_where_it_is_and_its_name_and_private_addresses_follow() {
    let known = found(vec![phone("a")], Some(keys(vec![listed("a", true)], None)));
    let here = own("ff", false);
    let plan = plan(&known, &allowed(&["a"]), &here, NOW);
    assert_eq!((&plan.wanted, plan.asked()), (&None, Some(Enroll::default())));
    let (name, private) = ("kiri.tail1234.ts.net:7341", "192.168.178.20:7341");
    let after = |before: &Found, addresses: &[&str]| {
        let mut after = before.clone();
        take_in(&mut after, &here, &plan, Some(reachable(addresses, &[]))).map(|()| after)
    };
    let addresses = |found: &Found| found.grant("ff").unwrap().addresses().to_vec();
    let named = after(&known, &[name, TAILNET, private]).unwrap();
    assert_eq!(addresses(&named), [name, TAILNET, private]);
    assert_eq!(
        named.grant("ff").unwrap().phones(),
        [listed("a", true)],
        "nobody loses access"
    );
    let unnamed = after(&named, &[TAILNET]).unwrap();
    assert_eq!(
        addresses(&unnamed),
        [name, TAILNET],
        "the resolver was silent, the local network was turned off"
    );
    assert!(
        after(&named, &["100.64.0.9:7341", private]).is_err(),
        "the same private address is no sign of the same machine"
    );
}

#[test]
fn a_server_in_no_tailnet_is_known_by_its_private_address() {
    let private = "192.168.178.20:7341".to_owned();
    assert!(is_at_one_of(
        std::slice::from_ref(&private),
        std::slice::from_ref(&private)
    ));
    assert!(!is_at_one_of(&[private.clone(), TAILNET.to_owned()], &[private]));
}

/// The server `fingerprint` that says its ids start with `prefix`, this Mac's own if `here`.
fn claims(fingerprint: &str, prefix: &str, here: bool) -> Own {
    Own {
        here,
        prefix: Some(prefix.into()),
        ..own(fingerprint, true)
    }
}

fn prefixes(found: &Found) -> Vec<(&str, Option<&str>)> {
    (found.grants.iter())
        .map(|(fingerprint, handed)| (fingerprint.as_str(), handed.prefix()))
        .collect()
}

#[test]
fn a_host_gets_no_prefix_another_server_has_and_this_macs_own_word_counts_most() {
    let mut records = found(vec![phone("a")], Some(keys(Vec::new(), None)));
    records.grants.push(("aa".into(), keys(Vec::new(), None)));
    let mac = Some("cafe");
    records.vouch(&claims("ff", "linux.1.0", false), &[], mac).unwrap();
    assert!(records.vouch(&claims("aa", "linux.1.0", false), &[], mac).is_err());
    assert!(
        records.vouch(&claims("aa", "cafe.1.0", false), &[], mac).is_err(),
        "this Mac's"
    );
    let published = ["mac-other.1.0".to_owned()];
    let another = claims("aa", "other.1.0", false);
    assert_eq!(records.to_look_up(&another).as_deref(), Some("mac-other.1.0"));
    assert!(records.vouch(&another, &published, mac).is_err(), "a Mac goes by it");
    assert_eq!(prefixes(&records), [("ff", Some("linux.1.0")), ("aa", None)]);

    records.grants[1].1.set_prefix(Some("cafe.1.0"));
    let own_server = claims("cc", "cafe.1.0", true);
    assert_eq!(records.to_look_up(&own_server), None);
    records.vouch(&own_server, &published, mac).unwrap();
    let after = [("ff", Some("linux.1.0")), ("aa", None), ("cc", Some("cafe.1.0"))];
    assert_eq!(prefixes(&records), after);
    assert!(
        !records.can_reach(&own_server),
        "a Mac in no tailnet keeps its ids though no iPhone reaches it"
    );
    records
        .vouch(&claims("ff", "linux.1.0", false), &["mac-linux.1.0".into()], mac)
        .unwrap();
    assert_eq!(prefixes(&records), after, "what it has it keeps");
}

#[test]
fn a_server_with_a_new_certificate_takes_its_old_records_place_and_no_other_servers() {
    let mut records = found(vec![phone("a")], Some(keys(Vec::new(), None)));
    records.grants[0].1.set_prefix(Some("linux.1.0"));
    let before = records.grants.clone();
    records.grants.push(("bb".into(), keys(Vec::new(), None)));
    let renewed = claims("bb", "linux.1.0", false);
    let old = claims("ff", "linux.1.0", false);
    let kept = |records: &Found, own: &Own, connected: &[&Own]| {
        let mut after = records.clone();
        after.replace_stale(own, connected);
        after.grant("ff").is_some()
    };
    assert!(!kept(&records, &renewed, &[&renewed]));
    assert!(kept(&records, &renewed, &[&renewed, &old]), "both are there, a clone");
    let unproven = Own {
        proven: false,
        ..renewed.clone()
    };
    assert!(kept(&records, &unproven, &[&unproven]));
    let mut another = records.clone();
    if let Handed::Keys(grant) = &mut another.grants[0].1 {
        grant.name = "dev@one".into();
    }
    assert!(kept(&another, &renewed, &[&renewed]), "this Mac calls it otherwise");

    records.replace_stale(&renewed, &[&renewed]);
    let published = ["mac-linux.1.0".to_owned()];
    records.vouch(&renewed, &published, Some("cafe")).unwrap();
    assert_eq!(prefixes(&records), [("bb", Some("linux.1.0"))]);
    assert_eq!(records.gone(&before), ["access-ff"]);
}

#[test]
fn the_record_of_a_removed_server_goes_unless_the_mac_is_connected_to_it() {
    let before = found(Vec::new(), Some(keys(Vec::new(), None)));
    let removed = ["dev@kiri".to_owned()];
    let mut after = before.clone();
    after.remove(&["dev@one".into()], &[]);
    after.remove(&removed, &[&own("ff", true)]);
    assert!(after.gone(&before.grants).is_empty());
    after.remove(&removed, &[]);
    assert_eq!(after.gone(&before.grants), ["access-ff"]);
    assert!(after.changes(&before.grants).is_empty());
}

#[test]
fn what_cannot_start_an_id_is_no_prefix() {
    assert!(is_prefix("00ff.6465.0"));
    for nonsense in ["", "a-b", "a b", "ä", &"a".repeat(201)] {
        assert!(!is_prefix(nonsense), "{nonsense}");
    }
}

#[test]
fn the_records_tell_iphones_from_servers() {
    let gone = PhoneKey {
        written: NOW - 2 * ide_companion::PHONE_KEY_LIFE.as_secs(),
        ..phone("gone")
    };
    let records = vec![
        (phone_record("a"), Some(to_json(&phone("a")))),
        (phone_record("other"), Some(to_json(&phone("b")))),
        (phone_record("gone"), Some(to_json(&gone))),
        (phone_record("unsealed"), None),
        ("access-aa".to_owned(), Some(to_json(&shared_grant("aa", TAILNET)))),
        ("access-ff".to_owned(), None),
        ("mac-x".to_owned(), None),
    ];
    let found = Found::of(records, NOW);
    assert_eq!(found.phones, [phone("a")]);
    assert_eq!(found.grant("aa"), Some(&Handed::Shared(shared_grant("aa", TAILNET))));
    assert_eq!(found.grant("ff"), Some(&Handed::Unreadable));
    assert_eq!(found.grants.len(), 2);
}

#[test]
fn a_server_that_made_no_device_printed_nothing() {
    assert!(parsed("").is_none());
    assert!(parsed("usage: ide-server serve").is_none());
    let made = r#"{"addresses":["100.64.0.1:7341"],"fingerprint":"ff","enrolled":[]}"#;
    assert!(parsed(made).is_some());
}
