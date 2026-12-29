use ide_peering::wire::{CentralLeaves, CentralMark, CentralWent, Contact as Seen, Known as Other};

use super::super::links::Untold;
use super::*;

const MAC: Key = None;

fn linux() -> Key {
    Some("l".to_owned())
}

fn place(key: Key, name: &str, knows: &str, central: CentralPlace) -> Place {
    let known = Other {
        server: knows.to_owned(),
        name: format!("{knows} by itself"),
        mac: knows == "mini",
        allowed: Vec::new(),
        contact: Seen::Connected,
        seen: None,
        state: None,
    };
    Place {
        name: name.to_owned(),
        told: Ok(Servers {
            server: name.to_lowercase(),
            mac: key.is_none(),
            known: vec![known],
            ..Servers::default()
        }),
        central: Some(central),
        key,
    }
}

fn with(id: &str, number: u64, used: bool) -> CentralPlace {
    CentralPlace {
        can: true,
        here: Some(CentralHere {
            mark: CentralMark { id: id.into(), number },
            on: true,
            used,
            ..CentralHere::default()
        }),
        ..CentralPlace::default()
    }
}

fn went(to: &str, at: u64, told: bool) -> CentralPlace {
    CentralPlace {
        can: true,
        went: Some(CentralWent {
            id: "m".into(),
            to: to.into(),
            at,
            told,
        }),
        ..CentralPlace::default()
    }
}

fn leaves(runs: bool) -> CentralPlace {
    CentralPlace {
        leaves: Some(CentralLeaves {
            id: "m".into(),
            to: "linux".into(),
            runs,
            ..CentralLeaves::default()
        }),
        ..with("c", 1, true)
    }
}

fn two(mac: CentralPlace, there: CentralPlace) -> [Place; 2] {
    [place(MAC, "Mac", "linux", mac), place(linux(), "Linux", "mac", there)]
}

fn untold(place: Place) -> Place {
    Place {
        told: Err(Untold::Because("away".into())),
        central: None,
        ..place
    }
}

/// Where it is by what `places` told, while those of `joined` answer and the app knows `ids` from before.
fn found(places: &[Place], joined: &[Key], ids: &[(&str, Key)]) -> Whereabouts {
    let key_of = |id: &str| {
        let is_it = |place: &&Place| place.told.as_ref().is_ok_and(|told| told.server == id);
        let told = places.iter().find(is_it).map(|place| place.key.clone());
        told.or_else(|| ids.iter().find(|(known, _)| *known == id).map(|(_, key)| key.clone()))
    };
    let is_joined = |key: &Key| joined.contains(key);
    find(
        places,
        &Contacts {
            key_of: &key_of,
            is_joined: &is_joined,
        },
    )
}

fn both() -> [Key; 2] {
    [MAC, linux()]
}

#[test]
fn it_is_asked_where_it_works_before_and_after_a_move() {
    let before = two(with("c", 1, true), CentralPlace::default());
    assert_eq!(found(&before, &both(), &[]).key(), Some(&MAC));
    let after = two(went("linux", 5, true), with("c", 2, true));
    assert_eq!(found(&after, &both(), &[]).key(), Some(&linux()));
    let back = two(with("c", 3, true), went("mac", 9, true));
    assert_eq!(found(&back, &both(), &[]).key(), Some(&MAC));
}

#[test]
fn while_it_moves_nobody_is_asked() {
    let moves = |runs| Whereabouts::Moves {
        from: Named::ThisMac,
        to: Named::Server("Linux".into()),
        runs,
    };
    for runs in [true, false] {
        assert_eq!(
            found(&two(leaves(runs), CentralPlace::default()), &both(), &[]),
            moves(runs)
        );
    }
    let handed_over = two(went("linux", 5, false), CentralPlace::default());
    assert_eq!(found(&handed_over, &both(), &[]), moves(true));
    let told_apart = two(went("linux", 5, true), CentralPlace::default());
    assert_eq!(
        found(&told_apart, &both(), &[]),
        moves(true),
        "the new server has not told yet that it began"
    );
    let begun = two(leaves(true), with("c", 2, true));
    assert_eq!(
        found(&begun, &both(), &[]).key(),
        Some(&linux()),
        "the old one told that before"
    );
}

#[test]
fn a_server_that_is_away_is_named_and_never_replaced_by_the_empty_one_here() {
    let [mac, there] = two(went("linux", 5, true), CentralPlace::default());
    let places = [mac, untold(there)];
    let known = found(&places, &[MAC], &[("linux", linux())]);
    assert_eq!(
        known,
        Whereabouts::At {
            key: linux(),
            name: Named::Server("Linux".into())
        }
    );
    let away = away(&known, Contact::Lost(None)).expect("it is away");
    assert!(away.title.contains("Linux") && away.text.is_some());

    let stranger = found(&places, &[MAC], &[]);
    assert_eq!(
        stranger,
        Whereabouts::Elsewhere {
            name: Named::Server("linux by itself".into()),
            mac: false
        }
    );
    assert!(super::away(&stranger, Contact::Joined).is_some_and(|away| away.leads));

    let mini = [place(MAC, "Mac", "mini", went("mini", 5, true))];
    assert!(matches!(
        found(&mini, &[MAC], &[]),
        Whereabouts::Elsewhere { mac: true, .. }
    ));
}

#[test]
fn the_last_word_counts_where_it_moved_on() {
    let mut places = two(went("linux", 5, true), went("mini", 9, true)).to_vec();
    assert!(matches!(found(&places, &both(), &[]), Whereabouts::Elsewhere { .. }));
    places[1].central = Some(went("mini", 2, true));
    places[0].central = Some(with("c", 3, true));
    assert_eq!(found(&places, &both(), &[]).key(), Some(&MAC));
    let outrun = two(with("c", 3, true), with("c", 2, true));
    assert_eq!(
        found(&outrun, &[MAC], &[]).key(),
        Some(&MAC),
        "that of before counts no more"
    );
}

#[test]
fn two_are_told_whether_or_not_the_servers_know_each_other() {
    let mut linked = two(with("a", 1, true), with("b", 1, true));
    let apart = found(&linked, &both(), &[]);
    assert!(matches!(apart, Whereabouts::Twice { linked: false, .. }));
    if let Some(central) = &mut linked[0].central {
        central.others = vec!["linux".into()];
    }
    let holds = found(&linked, &both(), &[]);
    assert_eq!(
        holds,
        Whereabouts::Twice {
            names: [Named::ThisMac, Named::Server("Linux".into())],
            linked: true
        }
    );
    assert_ne!(away(&apart, Contact::Joined), away(&holds, Contact::Joined));
}

#[test]
fn an_empty_one_gives_way_to_one_in_use() {
    let mut places = two(with("a", 1, false), with("b", 1, true));
    assert_eq!(found(&places, &both(), &[]).key(), Some(&linux()));
    if let Some(central) = &mut places[0].central {
        central.others = vec!["linux".into()];
    }
    let [mac, there] = places;
    let places = [mac, untold(there)];
    assert_eq!(found(&places, &[MAC], &[("linux", linux())]).key(), Some(&linux()));
}

#[test]
fn nobody_knows_before_this_macs_server_told_and_an_older_one_answers_for_itself() {
    let [mac, there] = two(with("c", 1, true), CentralPlace::default());
    assert_eq!(
        found(&[untold(mac.clone()), there], &[linux()], &[]),
        Whereabouts::Unknown
    );
    assert_eq!(away(&Whereabouts::Unknown, Contact::Joined), None);
    let older = Place { central: None, ..mac };
    assert_eq!(found(&[older], &[MAC], &[]).key(), Some(&MAC));
    let none = found(&two(CentralPlace::default(), CentralPlace::default()), &both(), &[]);
    assert_eq!(none, Whereabouts::Nowhere);
    assert!(away(&none, Contact::Joined).is_some_and(|away| away.leads));
}
