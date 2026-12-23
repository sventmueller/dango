use ide_companion::{GrantedPhone, KeyGrant, PhoneKey, from_json};
use ide_server::net::KeyPair;

use super::*;
use crate::{REMOVED, change_removed};

const NOW: u64 = 1_000_000_000;

/// This Mac's own server in `dir`, and the app's connection to it.
fn serving(dir: &std::path::Path) -> (Arc<ide_server::Hub>, Arc<Client>) {
    let endpoint = ide_wire::Endpoint::new(&dir.join("s"), &dir.join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    hub.network().place(dir.join("net"));
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    (hub, Arc::new(client))
}

fn devices(client: &Client) -> usize {
    match client.call(ide_wire::Call::Devices, Duration::from_secs(5)) {
        Ok(ide_wire::Reply::Devices(list)) => list.devices.len(),
        other => panic!("no devices: {other:?}"),
    }
}

#[test]
fn only_sealed_texts_count_and_a_missing_record_type_means_none() {
    let field = |sealed| {
        vec![(
            GRANT_FIELD.to_owned(),
            Value::Private {
                text: "x".into(),
                sealed,
            },
        )]
    };
    let records = vec![
        ("access-aa".to_owned(), field(true)),
        ("access-bb".to_owned(), field(false)),
    ];
    assert_eq!(
        held(Ok(records)),
        Ok(vec![
            ("access-aa".to_owned(), Some("x".to_owned())),
            ("access-bb".to_owned(), None)
        ])
    );
    let unknown = CloudError::CloudKit {
        code: 11,
        description: "Der Eintragstyp wurde nicht gefunden".into(),
    };
    assert_eq!(held(Err(unknown)), Ok(Vec::new()));
    let offline = CloudError::Other {
        domain: "NSURLErrorDomain".into(),
        code: -1009,
        description: "The Internet connection appears to be offline.".into(),
    };
    assert_eq!(held(Err(offline.clone())), Err(offline));
}

#[test]
fn a_new_iphone_gets_a_device_only_after_the_yes_and_then_one() {
    let dir = ide_core::testing::Scratch::new("grant-yes");
    let (_hub, client) = serving(dir.path());
    let ways = [Way::Local(Arc::downgrade(&client), "Studio".into())];
    let phone = PhoneKey {
        phone: "p".into(),
        public: KeyPair::new().unwrap().public().to_text(),
        written: NOW,
        holds: Vec::new(),
        refused: Vec::new(),
        name: Some("Neues iPhone".into()),
        vouched: Vec::new(),
    };
    let mut records = Found {
        phones: vec![phone.clone()],
        grants: Vec::new(),
    };
    let mut phones = Phones::default();
    let none = |_: &[String]| panic!("this Mac's own word needs no look");
    let tailnet = [std::net::IpAddr::from([100, 64, 0, 1])];
    let make = |way: &Way, wanted: &Enroll| {
        let Way::Local(client, _) = way else {
            panic!("only this Mac's own server")
        };
        let client = client.upgrade().unwrap();
        let machine = ide_server::grant::Machine {
            listening: &|_| tailnet.to_vec(),
            name: &|_| None,
        };
        ide_server::grant::enroll_at(&client, wanted, &machine).map_err(|error| Explained(error.to_string()))
    };
    let look = |records: &Found, phones: &Phones| {
        hand_on(&ways, &[], records.clone(), phones.clone(), (NOW, None), &make, none)
    };
    let first = look(&records, &phones);
    assert_eq!(devices(&client), 0);
    let asked = first.told.ask.first().expect("an iPhone nobody knows is asked about");
    assert_eq!(asked.name, "Neues iPhone");
    let [(record, text)] = &first.changes[..] else {
        panic!("one record: {:?}", first.changes)
    };
    let grant = from_json::<KeyGrant>(text).unwrap();
    assert_eq!(*record, format!("access-{}", grant.fingerprint));
    assert!(grant.phones.is_empty() && !grant.addresses.is_empty());
    records
        .grants
        .push((grant.fingerprint.clone(), crate::records::Handed::Keys(grant)));

    phones.first_look(&first.found, first.here.as_ref().unwrap(), NOW);
    phones.answer(asked, false, NOW);
    let refused = look(&records, &phones);
    assert!(refused.told.ask.is_empty() && refused.changes.is_empty());
    assert_eq!(devices(&client), 0);

    phones.allow("p", NOW);
    let allowed = look(&records, &phones);
    assert_eq!(devices(&client), 1);
    let grant = from_json::<KeyGrant>(&allowed.changes[0].1).unwrap();
    let named = GrantedPhone {
        phone: "p".into(),
        public: Some(phone.public.clone()),
    };
    assert_eq!(grant.phones, [named]);
    assert_eq!(allowed.enrolled, [(grant.fingerprint, phone.public.clone())]);
    let mut elsewhere = Phones::default();
    elsewhere.first_look(&records, &look(&records, &phones).here.unwrap(), NOW);
    assert_eq!(
        elsewhere.standing(&phone),
        Standing::Allowed,
        "a Mac that looks for the first time finds it at the server"
    );

    phones.note(&records, &allowed.enrolled);
    let device = ide_server::net::PublicKey::from_text(&phone.public)
        .unwrap()
        .device_id();
    client
        .call(ide_wire::Call::RevokeDevice { id: device }, Duration::from_secs(5))
        .unwrap();
    for knows in [&phones, &elsewhere] {
        let revoked = look(&records, knows);
        assert_eq!(devices(&client), 0, "though iCloud lists it nowhere");
        assert_eq!(revoked.told.withdrawn[0].0, "p");
        assert!(revoked.enrolled.is_empty() && revoked.changes.is_empty());
    }
    phones.withdraw("p", NOW);
    assert_eq!(phones.standing(&phone), Standing::Refused);
    phones.allow("p", u64::MAX);
    phones.withdraw("p", NOW);
    assert_eq!(
        phones.standing(&phone),
        Standing::Allowed,
        "an older look takes no new yes"
    );
    look(&records, &phones);
    assert_eq!(devices(&client), 1, "let in anew");
}

fn left(id: &str) -> PhoneKey {
    PhoneKey {
        phone: id.into(),
        public: KeyPair::new().unwrap().public().to_text(),
        written: NOW,
        holds: Vec::new(),
        refused: Vec::new(),
        name: None,
        vouched: Vec::new(),
    }
}

/// A look that found the keys of `there` and is to ask about `ask`.
fn looked(there: &[&PhoneKey], ask: &[&PhoneKey]) -> Outcome {
    Outcome {
        found: Found {
            phones: there.iter().map(|&phone| phone.clone()).collect(),
            grants: Vec::new(),
        },
        at: NOW,
        here: None,
        changes: Vec::new(),
        gone: Vec::new(),
        enrolled: Vec::new(),
        told: Answered {
            ask: ask.iter().map(|phone| Asked::of(phone)).collect(),
            ..Answered::default()
        },
        answered: Vec::new(),
    }
}

#[test]
fn a_question_stays_until_it_is_answered_and_a_no_keeps_the_others_away_for_a_day() {
    let (a, b) = (left("a"), left("b"));
    let (mut phones, mut pending) = (Phones::default(), Vec::new());
    let first = next_question(&mut phones, &mut pending, &looked(&[&a, &b], &[&a, &b]), NOW);
    assert_eq!(first, Some(Asked::of(&a)));
    let quiet_server = looked(&[&a, &b], &[]);
    let again = next_question(&mut phones, &mut pending, &quiet_server, NOW);
    assert_eq!(
        again, first,
        "it could not be shown, and its server does not answer twice"
    );

    phones.answer(&Asked::of(&a), false, NOW);
    assert_eq!(next_question(&mut phones, &mut pending, &quiet_server, NOW), None);
    let listed: Vec<String> = phones.refused().into_iter().map(|(id, ..)| id).collect();
    assert_eq!(listed, ["a", "b"], "the settings let the other one in");
    let tomorrow = NOW + 24 * 60 * 60;
    let later = next_question(&mut phones, &mut pending, &quiet_server, tomorrow);
    assert_eq!(later, Some(Asked::of(&b)));
    let gone = looked(&[&a], &[]);
    assert_eq!(next_question(&mut phones, &mut pending, &gone, tomorrow), None);
    assert!(pending.is_empty(), "it took its key back");
}

#[test]
fn no_way_keeps_a_server_connected() {
    let dir = ide_core::testing::Scratch::new("grant-way");
    let (_hub, client) = serving(dir.path());
    let way = Way::Local(Arc::downgrade(&client), "Mac".into());
    assert!(way.is_open() && way.own().is_some());
    drop(client);
    assert!(!way.is_open());
    assert!(way.own().is_none());
}

#[test]
fn a_server_is_asked_again_when_icloud_did_not_keep_its_answer() {
    let mut outcome = looked(&[], &[]);
    let record = ide_companion::grant_record;
    outcome.changes = vec![(record("aa"), "a".into()), (record("bb"), "b".into())];
    outcome.answered = ["aa", "bb", "cc"]
        .map(|server| (server.to_owned(), Enroll::default()))
        .to_vec();
    let kept = settled(
        &outcome.changes,
        |(name, _)| name,
        "test",
        |(name, _), done| done(only(name, &record("aa"))),
    );
    assert_eq!(kept, [record("aa")]);
    outcome.forget_unkept(&kept);
    let answered: Vec<&str> = outcome.answered.iter().map(|(server, _)| server.as_str()).collect();
    assert_eq!(answered, ["aa", "cc"], "nothing was to be kept for the last");
}

/// What iCloud says of `name` where it takes a change of the record `taken` alone.
fn only(name: &str, taken: &str) -> Result<(), CloudError> {
    if name == taken {
        return Ok(());
    }
    Err(CloudError::Other {
        domain: "NSURLErrorDomain".into(),
        code: -1009,
        description: "offline".into(),
    })
}

#[test]
fn a_removed_server_is_taken_back_again_until_icloud_deleted_its_record() {
    let grant = |name: &str, fingerprint: &str| {
        let grant = KeyGrant {
            name: name.into(),
            addresses: Vec::new(),
            fingerprint: fingerprint.into(),
            phones: Vec::new(),
            shared: None,
            prefix: None,
        };
        (fingerprint.to_owned(), crate::records::Handed::Keys(grant))
    };
    let found = Found {
        phones: Vec::new(),
        grants: vec![grant("gone", "aa"), grant("stays", "bb"), grant("other", "cc")],
    };
    let removed = ["gone", "stays", "never handed on"].map(str::to_owned).to_vec();
    let make = |_: &Way, _: &Enroll| -> Result<Option<Reachable>, Explained> { Ok(None) };
    let outcome = hand_on(&[], &removed, found, Phones::default(), (NOW, None), &make, |_| None);
    let record = ide_companion::grant_record;
    assert_eq!(outcome.gone, [record("aa"), record("bb")]);
    let deleted = settled(&outcome.gone, String::as_str, "test", |name, done| {
        done(only(name, &record("aa")));
    });
    let done = outcome.done_with(removed.clone(), &deleted);
    assert_eq!(done, ["gone", "never handed on"], "the other one is tried again");

    let dir = ide_core::testing::Scratch::new("grant-removed");
    let state = || ide_core::settings::State::load(dir.path().join("state.json"));
    change_removed(&mut state(), |names| names.extend(removed));
    change_removed(&mut state(), |names| names.retain(|name| !done.contains(name)));
    assert_eq!(state().get(&REMOVED), ["stays"], "also after a restart");
}

#[test]
fn the_servers_are_asked_side_by_side() {
    // Each waits for the other, so one after the other they would never end.
    let both = std::sync::Barrier::new(2);
    let given = side_by_side(&[1, 2], |number| {
        both.wait();
        number * 10
    });
    assert_eq!(given, [10, 20]);
}

#[test]
fn a_look_leaves_the_phones_and_the_question_it_came_to() {
    let phone = left("p");
    let (mut phones, mut pending) = (Phones::default(), Vec::new());
    let outcome = looked(&[&phone], &[&phone]);
    assert_eq!(
        outcome.take_into(&mut phones, &mut pending, NOW),
        Some(Asked::of(&phone))
    );
    assert_eq!(pending, [Asked::of(&phone)]);
    let gone = looked(&[], &[]);
    assert_eq!(gone.take_into(&mut phones, &mut pending, NOW), None);
    assert!(pending.is_empty(), "a key that is gone needs no answer");
}
