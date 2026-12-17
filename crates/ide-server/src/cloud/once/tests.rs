use super::*;

#[test]
fn a_command_runs_once_and_its_end_is_kept_until_it_expires() {
    let once = Once::default();
    assert_eq!(once.begin("c-1", 1_000.0, 1_000.0, true), Begun::New);
    assert_eq!(once.begin("c-1", 1_000.0, 1_100.0, true), Begun::Running);
    once.end("c-1", &Handled::Done);
    let ended = Begun::Ended(Box::new(Handled::Done), false);
    assert_eq!(once.begin("c-1", 1_000.0, 1_200.0, true), ended);
    once.written("c-1");
    assert_eq!(
        once.begin("c-1", 1_000.0, 1_200.0, true),
        Begun::Ended(Box::new(Handled::Done), true)
    );
    assert_eq!(once.wait("c-1", Duration::ZERO), Some(Handled::Done));
    assert!(once.taken("c-1"));
    let later = 1_000.0 + COMMAND_LIFETIME_MS + 1.0;
    assert_eq!(
        once.begin("c-1", 1_000.0, later, true),
        Begun::New,
        "an expired id is forgotten"
    );
}

#[test]
fn a_dropped_command_may_come_again_and_a_waiter_hears_the_end() {
    let once = std::sync::Arc::new(Once::default());
    assert_eq!(once.begin("c-2", 0.0, 0.0, true), Begun::New);
    once.drop_it("c-2");
    assert_eq!(once.wait("c-2", Duration::ZERO), None);
    assert_eq!(once.begin("c-2", 0.0, 0.0, true), Begun::New);
    let ender = std::sync::Arc::clone(&once);
    let ending = std::thread::spawn(move || ender.end("c-2", &Handled::Refused("no".into())));
    assert_eq!(
        once.wait("c-2", Duration::from_secs(10)),
        Some(Handled::Refused("no".into()))
    );
    ending.join().unwrap();
    assert_eq!(once.wait("c-1", Duration::from_secs(1)), None, "one never taken");
}

#[test]
fn a_restart_answers_what_ended_as_it_did_and_what_ran_as_unclear() {
    let scratch = ide_core::testing::Scratch::new("server-once-restart");
    let file = scratch.path().join("server-commands.json");
    let before = Once::default();
    before.keep_in(file.clone(), 0.0);
    assert_eq!(before.begin("running", 1_000.0, 1_000.0, true), Begun::New);
    assert_eq!(before.begin("done", 1_000.0, 1_000.0, true), Begun::New);
    before.end("done", &Handled::Done);
    before.written("done");
    assert_eq!(before.begin("refused", 1_000.0, 1_000.0, true), Begun::New);
    before.end("refused", &Handled::Refused("no".into()));
    assert_eq!(before.begin("fetch", 1_000.0, 1_000.0, false), Begun::New);
    assert_eq!(before.begin("dropped", 1_000.0, 1_000.0, true), Begun::New);
    before.drop_it("dropped");
    assert_eq!(before.begin("old", -COMMAND_LIFETIME_MS, 1_000.0, true), Begun::New);
    before.flush();

    let after = Once::default();
    after.keep_in(file.clone(), 2_000.0);
    let ended = |handled: Handled| Begun::Ended(Box::new(handled), false);
    assert_eq!(after.begin("running", 1_000.0, 2_000.0, true), ended(carry::unknown()));
    assert!(matches!(carry::unknown(), Handled::Unclear(_)));
    assert_eq!(
        after.begin("done", 1_000.0, 2_000.0, true),
        ended(Handled::Done),
        "the receipt is written again"
    );
    assert_eq!(
        after.begin("refused", 1_000.0, 2_000.0, true),
        ended(Handled::Refused("no".into()))
    );
    assert_eq!(
        after.begin("fetch", 1_000.0, 2_000.0, false),
        Begun::New,
        "a read runs again"
    );
    assert_eq!(after.begin("dropped", 1_000.0, 2_000.0, true), Begun::New);
    assert_eq!(
        after.begin("old", 1_000.0, 2_000.0, true),
        Begun::New,
        "an expired one is not taken in"
    );
}

#[test]
fn the_lines_a_prompt_went_after_are_kept_over_a_restart() {
    let scratch = ide_core::testing::Scratch::new("server-once-matching");
    let file = scratch.path().join("server-commands.json");
    let before = Once::default();
    before.keep_in(file.clone(), 0.0);
    before.begin("p", 1_000.0, 1_000.0, true);
    before.begin("q", 1_000.0, 1_000.0, true);
    let noted = Noted {
        shown: Some(2),
        print: Some("words".into()),
        printed: Some(1),
        promised: false,
    };
    before.note_matching("p", noted.clone()).expect("noted");
    before.end("p", &carry::unknown());
    before.end("q", &carry::unknown());
    drop(before);
    let after = Once::default();
    after.keep_in(file, 2_000.0);
    let kept = after.matching("p");
    assert_eq!(
        kept,
        Noted {
            promised: true,
            ..noted
        },
        "on the disk before its prompt went"
    );
    assert!(!kept.none_went());
    assert!(
        after.matching("q").none_went(),
        "taken but never noted, its prompt never went (F8)"
    );
}

#[test]
fn a_prompt_whose_note_cannot_be_written_does_not_go() {
    let scratch = ide_core::testing::Scratch::new("server-once-note");
    let dir = scratch.path().join("locked");
    std::fs::create_dir(&dir).expect("a folder");
    let once = Once::default();
    once.keep_in(dir.join("server-commands.json"), 0.0);
    assert_eq!(once.begin("p", 1_000.0, 1_000.0, true), Begun::New);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).expect("locked");
    let noted = once.note_matching("p", Noted::default());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("unlocked");
    assert!(noted.is_err());
}

#[test]
fn a_damaged_file_leaves_what_came_before_it_unclear_and_an_unreadable_one_lasting_commands_waiting() {
    let scratch = ide_core::testing::Scratch::new("server-once-damaged");
    let file = scratch.path().join("server-commands.json");
    std::fs::write(&file, b"{not json").unwrap();
    let once = Once::default();
    once.keep_in(file.clone(), 5_000.0);
    assert!(
        ide_core::atomic_write::bad_copy(&file).exists(),
        "a copy of what it held is kept"
    );
    assert_eq!(
        once.begin("before", 4_000.0, 5_000.0, true),
        Begun::Ended(Box::new(carry::unknown()), false),
        "it may have run before the restart"
    );
    assert!(!once.matching("before").none_went(), "nothing proves it never went");
    assert!(
        once.claim("before"),
        "a reconcile can take it, so iCloud gets an answer (C25)"
    );
    once.end("before", &carry::unknown());
    assert_eq!(once.begin("c-1", 6_000.0, 6_000.0, true), Begun::New);
    let journal::Read::Held(kept) = journal::read::<Vec<KeptEntry>>(&file) else {
        panic!("the file reads again");
    };
    assert!(
        kept.iter()
            .any(|kept| kept.id == "c-1" && kept.outcome == Kept::Running),
        "on the disk before it runs"
    );

    let blind = scratch.path().join("blind.json");
    std::fs::create_dir(&blind).unwrap();
    let once = Once::default();
    once.keep_in(blind.clone(), 0.0);
    assert!(
        matches!(once.begin("c-2", 0.0, 0.0, true), Begun::Refused(_)),
        "not run while the file is unknown"
    );
    assert_eq!(once.begin("read", 0.0, 0.0, false), Begun::New, "a read still runs");
    assert!(blind.is_dir(), "nothing was written over it");
    std::fs::remove_dir(&blind).unwrap();
    assert_eq!(once.begin("c-2", 0.0, 0.0, true), Begun::New, "taken once it reads");
    assert!(lasting(&Action::Stop { session: "p-a1".into() }));
    assert!(!lasting(&Action::Fetch(ide_companion::Want::Terminal {
        session: "p-t1".into()
    })));
}

#[test]
fn a_read_is_not_kept_a_full_table_refuses_and_a_passing_refusal_lets_the_id_come_again() {
    let once = Once::default();
    assert_eq!(once.begin("fetch", 0.0, 0.0, false), Begun::New);
    once.end("fetch", &Handled::Silent);
    assert!(!once.taken("fetch"), "a read is not kept (F23)");
    assert_eq!(once.begin("p", 0.0, 0.0, true), Begun::New);
    once.end("p", &Handled::NotRun("busy".into()));
    assert_eq!(
        once.begin("p", 0.0, 0.0, true),
        Begun::New,
        "it did not run and may come again"
    );
    for n in 1..COMMANDS {
        assert_eq!(once.begin(&format!("c-{n}"), 0.0, 0.0, true), Begun::New);
    }
    assert!(matches!(once.begin("more", 0.0, 0.0, true), Begun::Refused(_)));
    assert_eq!(
        once.begin("c-1", 0.0, 1.0, true),
        Begun::Running,
        "no id is forgotten in its lifetime"
    );
}

#[test]
fn only_one_way_reconciles_an_unclear_command() {
    let once = Once::default();
    assert_eq!(once.begin("u", 0.0, 0.0, true), Begun::New);
    once.end("u", &carry::unknown());
    assert!(once.claim("u"), "the first way takes it");
    assert!(!once.claim("u"), "the second does not");
    assert_eq!(
        once.begin("u", 0.0, 1.0, true),
        Begun::Running,
        "and waits for the first"
    );
    once.end("u", &Handled::Done);
    assert!(!once.claim("u"), "one that is no longer unclear is not reconciled");
}

#[test]
fn a_command_runs_only_once_its_id_is_on_the_disk() {
    let scratch = ide_core::testing::Scratch::new("server-once-unwritable");
    let locked = scratch.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    let once = Once::default();
    once.keep_in(locked.join("commands.json"), 0.0);
    assert!(matches!(once.begin("c", 0.0, 0.0, true), Begun::Refused(_)));
    assert!(!once.taken("c"), "it did not run and may come again");
}
