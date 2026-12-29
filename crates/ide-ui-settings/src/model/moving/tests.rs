use ide_peering::wire::{CentralArrives, CentralWent, Known as Other};

use super::*;

fn place(key: Option<&str>, name: &str, knows: &[&str], central: CentralPlace) -> Place {
    let known = knows.iter().map(|id| Other {
        server: (*id).to_owned(),
        name: format!("{id} by itself"),
        mac: false,
        allowed: Vec::new(),
        contact: ide_peering::wire::Contact::Connected,
        seen: None,
        state: None,
    });
    Place {
        key: key.map(str::to_owned),
        name: name.to_owned(),
        told: Ok(Servers {
            server: name.to_lowercase(),
            mac: key.is_none(),
            known: known.collect(),
            ..Servers::default()
        }),
        central: Some(central),
    }
}

fn without() -> CentralPlace {
    CentralPlace {
        can: true,
        ..CentralPlace::default()
    }
}

fn with(used: bool) -> CentralPlace {
    CentralPlace {
        here: Some(CentralHere {
            on: true,
            used,
            ..CentralHere::default()
        }),
        ..without()
    }
}

fn leaving(runs: bool) -> CentralPlace {
    CentralPlace {
        leaves: Some(CentralLeaves {
            id: "m".into(),
            to: "linux".into(),
            runs,
            bytes: Some(200),
            sent: 50,
            problem: (!runs).then(|| "why".into()),
        }),
        ..with(true)
    }
}

fn two(mac: CentralPlace, linux: CentralPlace) -> Vec<Place> {
    vec![
        place(None, "Mac", &["linux"], mac),
        place(Some("l"), "Linux", &["mac"], linux),
    ]
}

fn deeds(places: &[Place]) -> Vec<Deed> {
    let standing = standing(places, &|time| time.to_string()).expect("something to say");
    standing.offers.into_iter().map(|offer| offer.deed).collect()
}

#[test]
fn a_move_is_offered_to_connected_servers_with_room_and_macs_first() {
    let mut places = two(with(true), without());
    places.push(place(Some("m"), "Mini", &["mac"], with(false)));
    if let Ok(told) = &mut places[2].told {
        told.mac = true;
    }
    assert_eq!(
        plan(&places).expect("one").targets.len(),
        1,
        "both have to know the other"
    );
    if let Ok(told) = &mut places[0].told {
        let mut mini = told.known[0].clone();
        mini.server = "mini".into();
        told.known.push(mini);
    }
    let plan = plan(&places).expect("a move");
    let names: Vec<_> = plan.targets.iter().map(|target| target.name.as_str()).collect();
    assert_eq!(plan.from_named(), Named::ThisMac);
    assert_eq!((plan.from_name.as_str(), names), ("Mac", vec!["Mini", "Linux"]));
    assert_eq!(deeds(&places), [Deed::Move]);

    assert!(
        super::plan(&two(with(true), CentralPlace::default())).is_none(),
        "it cannot"
    );
    let alone = [place(None, "Mac", &[], with(true))];
    assert!(deeds(&alone).is_empty());
    let old = [Place {
        central: None,
        ..alone[0].clone()
    }];
    assert!(standing(&old, &|_| String::new()).is_none());
}

#[test]
fn one_that_broke_off_goes_on_to_the_same_server_or_back() {
    let places = two(leaving(false), without());
    assert_eq!(deeds(&places), [Deed::Back(None), Deed::Move]);
    let standing = standing(&places, &|_| String::new()).expect("something");
    assert_eq!(standing.problem.as_deref(), Some("why"));
    let begun = plan(&places).expect("it goes on").begun.expect("begun");
    assert_eq!(begun.id, "m");
    assert_eq!(deeds(&two(leaving(true), without())), [Deed::Move]);
    let apart = [place(None, "Mac", &[], leaving(false))];
    assert_eq!(deeds(&apart), [Deed::Back(None)], "nobody to go on with");
}

#[test]
fn of_two_the_user_keeps_one_and_an_unused_one_says_nothing() {
    let clash = |used, other: &str| CentralPlace {
        others: vec![other.into()],
        ..with(used)
    };
    let places = two(clash(true, "linux"), clash(true, "mac"));
    let keep = |keep: Named, other: Option<&str>| Deed::Keep {
        keep,
        others: vec![other.map(str::to_owned)],
    };
    assert_eq!(
        deeds(&places),
        [
            keep(Named::ThisMac, Some("l")),
            keep(Named::Server("Linux".into()), None)
        ]
    );
    let places = two(with(true), clash(false, "mac"));
    let standing = standing(&places, &|_| String::new()).expect("something");
    assert_eq!(standing.lines.len(), 1);
    assert_eq!(deeds(&places), [Deed::Move], "it can take the other one in");
}

#[test]
fn an_old_copy_can_go_and_where_there_is_none_a_new_one_begins() {
    let went = |told| CentralPlace {
        went: Some(CentralWent {
            id: "m".into(),
            to: "linux".into(),
            at: 1,
            told,
        }),
        old_until: Some(9),
        ..without()
    };
    assert_eq!(deeds(&two(went(true), with(true))), [Deed::DropOld(None), Deed::Move]);
    let moved = standing(&two(went(true), with(true)), &|_| "then".into()).expect("something");
    assert_eq!(moved.lines, [tf("Die Zentrale arbeitet auf {}.", &["Linux"])]);
    assert_eq!(
        moved.old,
        [tf(
            "Auf diesem Mac liegt bis {} eine alte Kopie, die nicht mehr arbeitet.",
            &["then"]
        )]
    );
    let begin = |at: Option<&str>, arrived| Deed::Begin {
        at: at.map(str::to_owned),
        arrived,
    };
    assert_eq!(
        deeds(&two(without(), without())),
        [begin(None, false), begin(Some("l"), false)]
    );
    assert_eq!(
        deeds(&two(went(false), without())),
        [Deed::DropOld(None)],
        "it is on its way"
    );
    let arrived = CentralPlace {
        arrives: Some(CentralArrives {
            id: "m".into(),
            from: "gone".into(),
            stage: ArrivalStage::Whole,
        }),
        ..without()
    };
    let deeds = deeds(&[place(Some("l"), "Linux", &[], arrived)]);
    assert_eq!(deeds, [begin(Some("l"), true), Deed::Back(Some("l".into()))]);
}

#[test]
fn a_linux_server_is_named_with_what_is_missing_there() {
    let plan = plan(&two(with(true), without())).expect("a move");
    let linux = plan.targets[0].clone();
    let missing = |target: &Target| {
        let parts = losses(&plan, target);
        let found = parts.into_iter().find(|(heading, _)| *heading == t("Fehlt danach"));
        found.map_or(0, |(_, lines)| lines.len())
    };
    assert_eq!(missing(&linux), 2);
    assert!(advice(&linux).contains("offen"));
    let mac = Target { mac: true, ..linux };
    assert_eq!(missing(&mac), 1);
    assert!(!advice(&mac).contains("offen"));
}

#[test]
fn the_course_follows_what_the_old_server_says() {
    assert_eq!(course(&leaving(true), "m"), Course::Runs(Some(0.25)));
    assert_eq!(course(&leaving(false), "m"), Course::Broken("why".into()));
    assert_eq!(course(&leaving(true), "n"), Course::Over);
    let went = |told| CentralPlace {
        went: Some(CentralWent {
            id: "m".into(),
            to: "linux".into(),
            at: 1,
            told,
        }),
        ..without()
    };
    assert_eq!(course(&went(false), "m"), Course::Waits);
    assert_eq!(course(&went(true), "m"), Course::Done);
    let steps: Vec<_> =
        std::iter::successors(Some(Step::Target), |step| (step.next() != *step).then(|| step.next())).collect();
    assert_eq!(steps, [Step::Target, Step::Losses, Step::Projects, Step::Progress]);
    assert_eq!(Step::Progress.back(), None);
}
