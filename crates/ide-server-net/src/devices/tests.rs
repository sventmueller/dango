use super::*;

#[test]
fn a_device_is_kept_privately_until_it_is_revoked() {
    let dir = ide_core::testing::Scratch::new("server-devices");
    let mut book = Book::load(dir.path());
    assert!(!book.wants_listener(false));
    assert!(book.wants_listener(true), "another server needs it as well");
    book.open_pairing().unwrap();
    assert!(book.wants_listener(false), "an open code needs the listener");
    let (id, key) = book.add("iPhone").unwrap();
    let mut again = Book::load(dir.path());
    assert_eq!(again.keys(&id).map(|keys| keys.current), Some(DeviceKey::Shared(key)));
    let mode = std::fs::metadata(dir.path().join(DEVICES)).unwrap().permissions();
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777, 0o600);
    assert!(again.wants_listener(false));
    assert!(again.revoke(&id).unwrap());
    assert!(again.keys(&id).is_none());
    assert!(!again.wants_listener(false));
}

#[test]
fn a_code_allows_a_few_attempts_only() {
    let dir = ide_core::testing::Scratch::new("server-code");
    let mut book = Book::load(dir.path());
    let code = book.open_pairing().unwrap().code;
    for _ in 0..CODE_ATTEMPTS {
        assert_eq!(book.attempt(), Some(code.clone()));
    }
    assert_eq!(book.attempt(), None);
}

#[test]
fn turned_off_the_listener_stays_off_with_devices() {
    let dir = ide_core::testing::Scratch::new("server-off");
    let mut book = Book::load(dir.path());
    book.add("Mac").unwrap();
    book.set_settings(NetworkSettings {
        listen: Listen::Off,
        port: 1,
        local_network: false,
    })
    .unwrap();
    assert!(!Book::load(dir.path()).wants_listener(false));
}

const DAY: u64 = 24 * 60 * 60;

/// A book whose file holds `devices`, as a server wrote it.
fn book_of(dir: &Path, devices: &serde_json::Value) -> Book {
    std::fs::write(dir.join(DEVICES), devices.to_string()).unwrap();
    Book::load(dir)
}

fn public() -> PublicKey {
    ide_wire_net::KeyPair::new().unwrap().public()
}

#[test]
fn a_device_moves_from_its_shared_key_to_its_own_only_once_that_was_proven() {
    let dir = ide_core::testing::Scratch::new("server-moving");
    let mut book = Book::load(dir.path());
    let (id, shared) = book.add("iPhone").unwrap();
    let (old, next) = (DeviceKey::Shared(shared), public());
    book.enroll(&id, old, next).unwrap();
    let mut book = Book::load(dir.path());
    let keys = book.keys(&id).unwrap();
    assert!(
        keys.current == old && keys.next == Some(next),
        "both hold after a restart"
    );
    book.admitted(&id, old);
    assert_eq!(
        book.keys(&id).unwrap().next,
        Some(next),
        "the old key proves nothing about the next"
    );
    let again = public();
    book.enroll(&id, old, again).unwrap();
    book.admitted(&id, DeviceKey::Public(next));
    assert!(
        book.keys(&id).unwrap().current == old,
        "a next key that was replaced is none"
    );
    book.admitted(&id, DeviceKey::Public(again));
    let book = Book::load(dir.path());
    let keys = book.keys(&id).unwrap();
    assert!(keys.current == DeviceKey::Public(again) && keys.next.is_none());
    assert!(
        !std::fs::read_to_string(dir.path().join(DEVICES))
            .unwrap()
            .contains(&shared.to_hex())
    );
}

#[test]
fn a_next_key_that_cannot_be_written_is_not_promised() {
    let dir = ide_core::testing::Scratch::new("server-unwritable");
    let mut book = Book::load(dir.path());
    let (id, shared) = book.add("iPhone").unwrap();
    std::fs::remove_file(dir.path().join(DEVICES)).unwrap();
    std::fs::create_dir(dir.path().join(DEVICES)).unwrap();
    assert!(book.enroll(&id, DeviceKey::Shared(shared), public()).is_err());
    assert_eq!(book.keys(&id).unwrap().next, None);
    assert!(book.register("Mac", public(), DeviceKind::Mac, &[]).is_err());
    assert_eq!(book.devices().len(), 1);
    assert!(book.revoke(&id).is_err(), "the user hears the file kept it");
    assert!(book.keys(&id).is_none(), "but it is out now");
}

#[test]
fn a_public_key_is_registered_once_and_never_takes_a_device_over() {
    let dir = ide_core::testing::Scratch::new("server-register");
    let mut book = Book::load(dir.path());
    let first = public();
    let id = book.register("iPhone", first, DeviceKind::Phone, &[]).unwrap();
    assert_eq!(id, first.device_id());
    let renewed = public();
    book.enroll(&id, DeviceKey::Public(first), renewed).unwrap();
    book.admitted(&id, DeviceKey::Public(renewed));
    assert_eq!(book.register("x", first, DeviceKind::Mac, &[]).unwrap(), id);
    assert_eq!(book.register("x", renewed, DeviceKind::Mac, &[]).unwrap(), id);
    assert_eq!(book.peer(&id).unwrap().kind, DeviceKind::Phone);
    assert!(
        book.keys(&id).unwrap().current == DeviceKey::Public(renewed),
        "its renewed key stays"
    );
    assert_ne!(
        book.register("iPhone", public(), DeviceKind::Phone, &[]).unwrap(),
        id,
        "a name is no identity"
    );
}

/// What the file keeps of a device called `id` that was paired and last connected that many days before `now`.
fn kept_device(now: u64, id: &str, paired: u64, seen: Option<u64>) -> serde_json::Value {
    serde_json::json!({"id": id, "name": id, "key": "00".repeat(32), "paired": now - paired * DAY,
        "seen": seen.map(|seen| now - seen * DAY)})
}

#[test]
fn a_device_away_for_half_a_year_loses_its_access_and_a_connected_one_never_does() {
    let dir = ide_core::testing::Scratch::new("server-lapse");
    let now = now();
    let devices = serde_json::json!([
        kept_device(now, "gone", 400, Some(181)),
        kept_device(now, "never", 181, None),
        kept_device(now, "recent", 400, Some(179)),
        kept_device(now, "new", 1, None),
        kept_device(now, "connected", 400, Some(181)),
    ]);
    let mut book = book_of(dir.path(), &devices);
    assert!(
        book.keys("gone").is_none() && book.keys("never").is_none(),
        "before anyone looked"
    );
    assert!(book.keys("recent").is_some() && book.keys("new").is_some());
    let live = ["connected".to_owned()];
    book.lapse_at(now, &live).unwrap();
    let keyless = |dir: &Path| {
        let devices = serde_json::from_slice::<Vec<Device>>(&std::fs::read(dir.join(DEVICES)).unwrap()).unwrap();
        (devices.into_iter().filter(|device| device.key.is_empty()))
            .map(|device| device.id)
            .collect::<Vec<_>>()
    };
    assert!(keyless(dir.path()).is_empty(), "one look takes nothing for good");
    let mut book = Book::load(dir.path());
    book.lapse_at(now + DAY - 1, &live).unwrap();
    assert!(keyless(dir.path()).is_empty(), "nor do two within a day");
    book.lapse_at(now + DAY, &live).unwrap();
    assert_eq!(keyless(dir.path()), ["gone", "never"]);
    let lapsed = |book: &Book| {
        (book.devices().into_iter().filter(|device| device.lapsed))
            .map(|device| device.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(lapsed(&Book::load(dir.path())), ["gone", "never"]);
    assert!(book.keys("connected").is_some() && book.keys("gone").is_none());
    book.lapse_at(now - 100 * DAY, &live).unwrap();
    assert_eq!(lapsed(&book), ["gone", "never"], "what is gone does not come back");
}

#[test]
fn a_clock_that_jumps_ahead_and_back_takes_no_devices_access() {
    let dir = ide_core::testing::Scratch::new("server-jump");
    let now = now();
    let mut book = book_of(dir.path(), &serde_json::json!([kept_device(now, "d", 10, Some(1))]));
    for jump in [400 * DAY, 800 * DAY] {
        book.lapse_at(now + jump, &[]).unwrap();
        assert!(book.devices[0].has_lapsed(now + jump), "refused while it lasts");
        book.lapse_at(now + DAY, &[]).unwrap();
        assert!(book.keys("d").is_some());
        assert_eq!(book.devices[0].lapsed, None, "the next jump starts anew");
    }
    assert!(Book::load(dir.path()).keys("d").is_some());
}

#[test]
fn a_lapsed_device_registered_again_takes_its_own_place() {
    let dir = ide_core::testing::Scratch::new("server-back");
    let now = now();
    let key = public();
    let mut kept = kept_device(now, "older-id", 400, Some(181));
    kept["key"] = key.to_text().into();
    let mut book = book_of(dir.path(), &serde_json::json!([kept]));
    let id = book.register("iPhone", key, DeviceKind::Phone, &[]).unwrap();
    assert_eq!(id, key.device_id());
    let devices = Book::load(dir.path()).devices();
    assert_eq!(devices.len(), 1, "the lapsed one made room");
    assert!(!devices[0].lapsed);
}

#[test]
fn a_registered_iphone_takes_the_place_of_its_lapsed_devices_and_of_no_other() {
    let dir = ide_core::testing::Scratch::new("server-replaces");
    let now = now();
    let devices = serde_json::json!([
        kept_device(now, "lapsed", 400, Some(181)),
        kept_device(now, "other", 400, Some(181)),
        kept_device(now, "connects", 10, Some(1)),
    ]);
    let mut book = book_of(dir.path(), &devices);
    let replaces = ["lapsed".to_owned(), "connects".to_owned()];
    let id = (book.register("iPhone", public(), DeviceKind::Phone, &replaces)).unwrap();
    let left: Vec<String> = book.devices().into_iter().map(|device| device.id).collect();
    assert_eq!(left, ["other", "connects", id.as_str()]);
    assert!(book.revoked().is_empty(), "nobody revoked anything");
}

#[test]
fn a_revoked_iphone_is_remembered_until_it_is_registered_again() {
    let dir = ide_core::testing::Scratch::new("server-revoked");
    let mut book = Book::load(dir.path());
    let key = public();
    let id = book.register("iPhone", key, DeviceKind::Phone, &[]).unwrap();
    let mac = book.register("Studio", public(), DeviceKind::Mac, &[]).unwrap();
    assert!(book.revoke(&mac).unwrap() && book.revoke(&id).unwrap());
    assert!(!book.revoke("nobody").unwrap());
    let ids = |book: &Book| book.revoked().into_iter().map(|device| device.id).collect::<Vec<_>>();
    assert_eq!(ids(&Book::load(dir.path())), [id.as_str()]);
    book.register("iPhone", key, DeviceKind::Phone, &[]).unwrap();
    assert!(ids(&Book::load(dir.path())).is_empty());

    for index in 0..=REMEMBERED {
        let device = serde_json::from_value(kept_device(now(), &index.to_string(), 1, None)).unwrap();
        book.remember(&device).unwrap();
    }
    assert_eq!(ids(&book).len(), REMEMBERED);
    assert_eq!(ids(&book)[0], "1", "the oldest one goes");
}

#[test]
fn the_last_sight_of_a_device_does_not_go_back_with_the_clock() {
    let dir = ide_core::testing::Scratch::new("server-clock");
    let ahead = now() + 100 * DAY;
    let devices = serde_json::json!([
        {"id": "d", "name": "d", "key": "00".repeat(32), "paired": 1, "seen": ahead}
    ]);
    let mut book = book_of(dir.path(), &devices);
    let key = book.keys("d").unwrap().current;
    book.admitted("d", key);
    assert_eq!(book.devices()[0].seen_ms, Some(ahead * 1000));
}

#[test]
fn a_device_from_before_kinds_counts_as_an_iphone_whatever_its_name() {
    let dir = ide_core::testing::Scratch::new("server-kinds");
    let devices = serde_json::json!([
        {"id": "d", "name": "Mac", "key": "00".repeat(32), "paired": now(), "seen": null}
    ]);
    let mut book = book_of(dir.path(), &devices);
    assert_eq!(book.peer("d").unwrap().kind, DeviceKind::Phone);
    let mac = book.register("Studio", public(), DeviceKind::Mac, &[]).unwrap();
    assert_eq!(Book::load(dir.path()).peer(&mac).unwrap().kind, DeviceKind::Mac);
}

#[test]
fn a_device_of_unknown_kind_gets_the_one_a_local_client_registers_it_with_and_keeps_it() {
    let dir = ide_core::testing::Scratch::new("server-kind-told");
    let key = public();
    let devices = serde_json::json!([
        {"id": "d", "name": "Mac", "key": key.to_text(), "paired": now(), "seen": null}
    ]);
    let mut book = book_of(dir.path(), &devices);
    assert_eq!(book.peer("d").unwrap().kind, DeviceKind::Phone);
    assert_eq!(book.register("Studio", key, DeviceKind::Mac, &[]).unwrap(), "d");
    assert_eq!(Book::load(dir.path()).peer("d").unwrap().kind, DeviceKind::Mac);
    book.register("iPhone", key, DeviceKind::Phone, &[]).unwrap();
    assert_eq!(book.peer("d").unwrap().kind, DeviceKind::Mac);
    assert_eq!(book.devices().len(), 1);
}

#[test]
fn a_revocation_outweighs_every_word_given_before_it_and_no_later_one() {
    let dir = ide_core::testing::Scratch::new("server-barred");
    let mut book = Book::load(dir.path());
    let (old, renewed) = (public(), public());
    let id = book.register("iPhone", old, DeviceKind::Phone, &[]).unwrap();
    let word = |at_ms| Allowance {
        at_ms,
        devices: vec![id.clone()],
    };
    assert!(!book.is_barred(old, None), "it has access");
    book.revoke(&id).unwrap();
    let revoked = book.revoked()[0].revoked_ms;
    assert!(book.is_barred(old, None) && book.is_barred(old, Some(&word(revoked))));
    assert!(book.is_barred(renewed, Some(&word(revoked))), "its next key neither");
    assert!(!book.is_barred(renewed, None), "nobody says it was that device");
    assert!(!book.is_barred(old, Some(&word(revoked + 1))) && !book.is_barred(renewed, Some(&word(revoked + 1))));
}

#[test]
fn a_damaged_list_of_devices_is_kept_aside_and_what_reads_of_it_stays() {
    let dir = ide_core::testing::Scratch::new("server-damaged");
    let devices = serde_json::json!([kept_device(now(), "d", 1, None), {"id": 7}]);
    let mut book = book_of(dir.path(), &devices);
    assert!(book.keys("d").is_some());
    book.register("iPhone", public(), DeviceKind::Phone, &[]).unwrap();
    let bad = || std::fs::read(dir.path().join("devices.json.bad")).unwrap();
    assert_eq!(bad(), devices.to_string().into_bytes());
    std::fs::write(dir.path().join(DEVICES), b"[{").unwrap();
    assert!(Book::load(dir.path()).devices().is_empty());
    assert_eq!(bad(), b"[{");
}

#[test]
fn a_list_of_devices_that_cannot_be_read_is_not_written_over_and_is_read_once_it_can_be() {
    let dir = ide_core::testing::Scratch::new("server-unread");
    let id = Book::load(dir.path()).add("iPhone").unwrap().0;
    let (file, away) = (dir.path().join(DEVICES), dir.path().join("away"));
    std::fs::rename(&file, &away).unwrap();
    std::fs::create_dir(&file).unwrap();
    let mut book = Book::load(dir.path());
    assert!(book.register("Mac", public(), DeviceKind::Mac, &[]).is_err());
    assert!(book.revoke(&id).is_err(), "nobody hears the device is not there");
    assert!(book.lapse(&[]).is_err());
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&away, &file).unwrap();
    book.lapse(&[]).unwrap();
    assert!(book.keys(&id).is_some());
}

#[test]
fn where_the_revoked_devices_were_lost_only_a_later_word_lets_one_in() {
    let dir = ide_core::testing::Scratch::new("server-lost");
    std::fs::write(dir.path().join(REVOKED), b"{").unwrap();
    let before = now() * 1000;
    let book = Book::load(dir.path());
    let word = |at_ms| Allowance {
        at_ms,
        devices: Vec::new(),
    };
    for book in [&book, &Book::load(dir.path())] {
        assert!(book.is_barred(public(), Some(&word(before))));
        assert!(!book.is_barred(public(), Some(&word(before + 60_000))));
        assert!(book.revoked().is_empty(), "it is no device");
    }
}
