use ide_companion::{GrantedPhone, KeyGrant};
use ide_server::net::KeyPair;

use super::super::plan::Handed;
use super::*;

const NOW: u64 = 1_000_000_000;

fn phone(id: &str, pair: &KeyPair) -> PhoneKey {
    PhoneKey {
        phone: id.into(),
        public: pair.public().to_text(),
        written: NOW,
        holds: Vec::new(),
        refused: Vec::new(),
        name: None,
        vouched: Vec::new(),
    }
}

fn pair() -> KeyPair {
    KeyPair::new().unwrap()
}

/// Records of one server that name the iPhone `listed`, and the keys `phones` left.
fn found(listed: &str, shared: Option<&str>, phones: Vec<PhoneKey>) -> Found {
    let grant = KeyGrant {
        name: "Studio".into(),
        addresses: Vec::new(),
        fingerprint: "ff".into(),
        phones: vec![GrantedPhone {
            phone: listed.into(),
            public: None,
        }],
        shared: shared.map(str::to_owned),
        prefix: None,
    };
    Found {
        phones,
        grants: vec![("ff".into(), Handed::Keys(grant))],
    }
}

/// What the server `ff` says it let in: the devices of `pairs`, and the one iPhones shared.
fn live(pairs: &[&KeyPair]) -> Vec<(String, Vec<String>)> {
    let devices = (pairs.iter()).map(|pair| pair.public().device_id());
    vec![("ff".into(), devices.chain(["d-1".to_owned()]).collect())]
}

#[test]
fn the_first_look_lets_in_only_whom_a_server_lists_whatever_icloud_says() {
    let (mine, spoofed) = (pair(), pair());
    let holding = PhoneKey {
        holds: vec!["ff".into()],
        ..phone("holds", &spoofed)
    };
    let before = found(
        "named",
        Some("d-1"),
        vec![phone("mine", &mine), holding.clone(), phone("named", &spoofed)],
    );
    let mut phones = Phones::default();
    phones.first_look(&before, &live(&[&mine]), NOW);
    assert_eq!(phones.standing(&phone("mine", &mine)), Standing::Allowed);
    assert!(phones.was_at("mine", "ff") && !phones.was_at("mine", "aa"));
    assert_eq!(phones.standing(&holding), Standing::Unknown, "it says so itself");
    assert_eq!(
        phones.standing(&phone("named", &spoofed)),
        Standing::Unknown,
        "a record says so"
    );
    assert_eq!(
        phones.standing(&phone("mine", &pair())),
        Standing::Unknown,
        "its id alone is no key"
    );
    let late = found("late", None, vec![phone("late", &spoofed)]);
    phones.first_look(&late, &live(&[&spoofed]), NOW + 1);
    assert_eq!(phones.standing(&phone("late", &spoofed)), Standing::Unknown);
}

#[test]
fn an_iphone_moves_off_a_shared_device_for_a_while_and_only_where_a_server_lists_it() {
    let mut phones = Phones::default();
    phones.first_look(&found("p", Some("d-1"), Vec::new()), &[], NOW);
    assert!(phones.is_moving("ff", "d-1", NOW + 1) && !phones.is_moving("ff", "d-2", NOW + 1));
    assert!(!phones.is_moving("ff", "d-1", NOW + MOVING.as_secs() + 1));
    let mut confirmed = phones.clone();
    confirmed.confirm(&live(&[]));
    assert!(confirmed.is_moving("ff", "d-1", NOW));
    phones.confirm(&[("ff".into(), vec!["d-9".into()]), ("aa".into(), vec!["d-1".into()])]);
    assert!(!phones.is_moving("ff", "d-1", NOW), "iCloud made it up");
}

#[test]
fn a_renewed_key_counts_where_the_one_before_vouches_for_it() {
    let (first, second, third) = (pair(), pair(), pair());
    let mut phones = Phones::default();
    phones.answer(&Asked::of(&phone("p", &first)), true, NOW);
    let mut renewed = phone("p", &second);
    assert_eq!(phones.standing(&renewed), Standing::Unknown);
    renewed.vouched = vec![third.vouch(&renewed.renewal()).unwrap()];
    assert_eq!(
        phones.standing(&renewed),
        Standing::Unknown,
        "a word of nobody it knows"
    );
    renewed.vouched.push(first.vouch(&renewed.renewal()).unwrap());
    assert_eq!(phones.standing(&renewed), Standing::Allowed);
    let other = PhoneKey {
        phone: "q".into(),
        ..renewed.clone()
    };
    assert_eq!(
        phones.standing(&other),
        Standing::Unknown,
        "the word is for that iPhone"
    );
    phones.note(
        &found("p", None, vec![renewed.clone()]),
        &[("ff".into(), renewed.public.clone())],
    );
    renewed.vouched.clear();
    assert_eq!(phones.standing(&renewed), Standing::Allowed, "it is the known key now");
    assert!(phones.was_at("p", "ff"));
    let told = phones.told(&renewed, Some("claimed"));
    assert_eq!(told.at_ms, NOW * 1000);
    let devices = [
        first.public().device_id(),
        second.public().device_id(),
        "claimed".into(),
    ];
    assert_eq!(told.devices, devices, "its older key counts as well");
    let stranger = phones.told(&phone("p", &third), Some("claimed"));
    assert_eq!(
        (stranger.at_ms, stranger.devices.len()),
        (0, 1),
        "the yes was for another key"
    );

    phones.revoked("another device");
    assert_eq!(phones.standing(&renewed), Standing::Allowed);
    phones.revoked(&first.public().device_id());
    assert_eq!(phones.standing(&renewed), Standing::Refused, "nobody is asked again");
    phones.allow("p", NOW + 5);
    assert_eq!(phones.told(&renewed, None).at_ms, (NOW + 5) * 1000);
    assert!(!phones.was_at("p", "ff"), "the new yes counts everywhere");
}

#[test]
fn a_no_is_remembered_whatever_the_key_and_can_be_taken_back() {
    let mine = pair();
    let mut phones = Phones::default();
    let asked = Asked::of(&PhoneKey {
        name: Some("Svens iPhone".into()),
        ..phone("p", &mine)
    });
    phones.answer(&asked, false, NOW);
    let kept = serde_json::to_string(&phones).unwrap();
    let mut phones: Phones = serde_json::from_str(&kept).unwrap();
    assert_eq!(phones.standing(&phone("p", &pair())), Standing::Refused);
    phones.note(&found("p", None, vec![phone("p", &mine)]), &[]);
    let mark = ide_companion::key_mark(&mine.public().to_text());
    assert_eq!(phones.refused(), [("p".into(), "Svens iPhone".into(), mark)]);
    phones.allow("p", NOW);
    assert_eq!(phones.standing(&phone("p", &mine)), Standing::Allowed);
    assert_eq!(
        phones.standing(&phone("p", &pair())),
        Standing::Unknown,
        "the yes is for that key"
    );
    assert!(phones.refused().is_empty());
}

#[test]
fn a_no_keeps_questions_away_for_a_day_and_not_the_yes() {
    let mut phones = Phones::default();
    let asked = Asked::of(&phone("p", &pair()));
    phones.answer(&asked, true, NOW);
    assert!(!phones.is_quiet(NOW));
    phones.answer(&asked, false, NOW);
    let day = QUIET.as_secs();
    assert!(phones.is_quiet(NOW) && phones.is_quiet(NOW + day - 1));
    assert!(!phones.is_quiet(NOW + day));
    assert!(
        !phones.is_quiet(NOW - day),
        "a clock set right does not silence for long"
    );
}

#[test]
fn the_settings_list_a_few_iphones_nobody_was_asked_about_while_they_are_there() {
    let mine = pair();
    let mut phones = Phones::default();
    phones.answer(&Asked::of(&phone("mine", &mine)), true, NOW);
    phones.list(&Asked::of(&phone("mine", &pair())));
    assert_eq!(phones.standing(&phone("mine", &mine)), Standing::Allowed);
    let many: Vec<PhoneKey> = (0..LISTED + 5).map(|index| phone(&index.to_string(), &mine)).collect();
    for one in &many {
        phones.list(&Asked::of(one));
    }
    assert_eq!(phones.refused().len(), LISTED);
    assert_eq!(phones.standing(&many[0]), Standing::Unknown, "still to be asked about");
    phones.note(&found("0", None, many[..1].to_vec()), &[]);
    assert_eq!(phones.refused().len(), 1, "the others took their keys back");
    phones.allow("0", NOW);
    assert_eq!(phones.standing(&many[0]), Standing::Allowed);
}

#[test]
fn an_iphones_name_cannot_pass_for_the_question_around_it() {
    assert_eq!(shown_name(None), "iPhone");
    assert_eq!(shown_name(Some(" \n\u{202e} ")), "iPhone");
    assert_eq!(shown_name(Some("Svens\niPhone“ \u{7}")), "Svens iPhone");
    assert_eq!(shown_name(Some(&"x".repeat(100))).len(), NAME);
}
