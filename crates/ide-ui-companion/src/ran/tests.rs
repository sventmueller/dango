use ide_companion::Want;

use super::*;

fn stop(id: &str, sent: f64) -> Command {
    Command {
        id: id.into(),
        sent,
        action: Action::Stop { session: "s".into() },
        spoken: false,
    }
}

#[test]
fn a_command_runs_once_and_is_answered_again_as_it_ended_until_it_expires() {
    let mut ran = Ran::default();
    let command = stop("c1", 1_000.0);
    assert_eq!(ran.begin(&command, 1_000.0), Begun::New);
    assert_eq!(ran.begin(&command, 1_100.0), Begun::Busy, "it still runs");
    let refused = Err(Failed::Refused(Explained("no".into())));
    assert!(ran.end("c1", &refused, 1_200.0), "a lasting one is written to the file");
    assert_eq!(ran.begin(&command, 1_300.0), Begun::Busy, "the answer just went out");
    assert_eq!(ran.begin(&command, 1_200.0 + AGAIN_AFTER_MS), Begun::Ended(refused));
    assert!(ran.taken("c1"));
    let later = 1_000.0 + COMMAND_LIFETIME_MS + 1.0;
    assert_eq!(ran.begin(&command, later), Begun::New, "an expired id is forgotten");
    assert!(!ran.end("unknown", &Ok(()), later));
}

#[test]
fn a_read_that_ended_is_not_answered_again_nor_kept() {
    let mut ran = Ran::default();
    let fetch = Command {
        id: "f1".into(),
        sent: 0.0,
        action: Action::Fetch(Want::Git { workspace: "w".into() }),
        spoken: false,
    };
    assert_eq!(ran.begin(&fetch, 0.0), Begun::New);
    assert!(!ran.end("f1", &Ok(()), 0.0));
    assert_eq!(ran.begin(&fetch, AGAIN_AFTER_MS), Begun::Read);
    ran.keep_in(PathBuf::from("/nowhere"), nothing(), 0.0);
    assert_eq!(ran.to_keep().map(|(_, kept)| kept), Some(Vec::new()));
}

#[test]
fn a_command_that_did_not_run_may_come_again() {
    let mut ran = Ran::default();
    let command = stop("c2", 0.0);
    assert_eq!(ran.begin(&command, 0.0), Begun::New);
    assert!(ran.drop_it("c2"));
    assert!(!ran.taken("c2"));
    assert_eq!(ran.begin(&command, 0.0), Begun::New);
}

#[test]
fn a_relaunch_neither_runs_a_kept_command_again_nor_forgets_one_that_was_running() {
    let dir = ide_core::testing::Scratch::new("companion-ran");
    let file = file_in(dir.path(), 3);
    assert_eq!(file, dir.path().join("commands-3.json"));
    let mut before = Ran::default();
    before.keep_in(file.clone(), read(&file, 0.0), 0.0);
    assert_eq!(before.begin(&stop("done", 0.0), 0.0), Begun::New);
    before.end("done", &Ok(()), 0.0);
    assert_eq!(before.begin(&stop("running", 0.0), 0.0), Begun::New);
    assert_eq!(before.begin(&stop("old", -COMMAND_LIFETIME_MS), 0.0), Begun::New);
    let (to, kept) = before.to_keep().unwrap();
    ide_core::atomic_write::write_json(&to, &kept).unwrap();
    let mut after = Ran::default();
    let owed = after.keep_in(file.clone(), read(&file, 1_000.0), 1_000.0);
    assert_eq!(owed, ["running"]);
    assert_eq!(after.begin(&stop("done", 0.0), 1_000.0), Begun::Ended(Ok(())));
    let unclear = Begun::Ended(Err(Failed::Unclear(unknown())));
    assert_eq!(after.begin(&stop("running", 0.0), 1_000.0), unclear);
    assert!(!after.taken("old"), "one past its lifetime is not taken in");
}

#[test]
fn a_prompt_that_ran_at_a_relaunch_is_reconciled_against_its_thread_instead_of_answered_unclear() {
    let dir = ide_core::testing::Scratch::new("companion-ran-prompt");
    let file = file_in(dir.path(), 1);
    let mut before = Ran::default();
    before.keep_in(file.clone(), read(&file, 0.0), 0.0);
    assert_eq!(before.begin(&stop("prompt", 0.0), 0.0), Begun::New);
    let noted = Noted {
        session: "s".into(),
        text: "go".into(),
        before: 1,
    };
    before.note("prompt", noted.clone());
    let (to, kept) = before.to_keep().unwrap();
    ide_core::atomic_write::write_json(&to, &kept).unwrap();
    let mut after = Ran::default();
    assert!(
        after.keep_in(file.clone(), read(&file, 1_000.0), 1_000.0).is_empty(),
        "no unclear answer owed (F17)"
    );
    assert_eq!(after.begin(&stop("prompt", 0.0), 1_000.0), Begun::Reconcile(noted));
    after.runs_again("prompt");
    assert_eq!(
        after.begin(&stop("prompt", 0.0), 1_000.0 + AGAIN_AFTER_MS),
        Begun::Busy,
        "it runs now"
    );
}

/// What a commands file that is not there yet reads as.
fn nothing() -> Read {
    Read::Known {
        kept: Vec::new(),
        unsure: None,
    }
}

fn found_damaged(at: f64) -> Read {
    Read::Known {
        kept: Vec::new(),
        unsure: Some(at),
    }
}

#[test]
fn after_a_damaged_file_a_command_from_before_is_unclear_and_never_runs_again() {
    let dir = ide_core::testing::Scratch::new("companion-ran-damaged");
    let file = file_in(dir.path(), 1);
    assert_eq!(read(&file, 5.0), nothing(), "no file yet");
    std::fs::write(&file, b"{not json").unwrap();
    let mut ran = Ran::default();
    assert!(ran.keep_in(file.clone(), read(&file, 10.0), 10.0).is_empty());
    let unclear = Begun::Ended(Err(Failed::Unclear(unknown())));
    assert_eq!(ran.begin(&stop("before", 9.0), 11.0), unclear);
    assert_eq!(
        ran.begin(&stop("before", 9.0), 12.0),
        Begun::Busy,
        "answered a moment ago"
    );
    assert_eq!(
        ran.begin(&stop("ahead", 10.0 + COMMAND_AHEAD_MS), 12.0),
        unclear,
        "it may have run before the damage, as the iPhone's clock may be that far ahead (E476)"
    );
    let later = 11.0 + COMMAND_AHEAD_MS;
    assert_eq!(ran.begin(&stop("after", later), later), Begun::New);
    let fetch = Command {
        action: Action::Fetch(Want::Git { workspace: "w".into() }),
        ..stop("read", 9.0)
    };
    assert_eq!(ran.begin(&fetch, 12.0), Begun::New, "a read may run twice");

    let (to, kept) = ran.to_keep().unwrap();
    ide_core::atomic_write::write_json(&to, &kept).unwrap();
    let mut next = Ran::default();
    next.keep_in(file.clone(), read(&file, 20.0), 20.0);
    assert_eq!(
        next.begin(&stop("another", 9.5), 21.0),
        unclear,
        "the next launch knows it"
    );
    let Read::Known { unsure, .. } = read(&file, 10.0 + COMMAND_LIFETIME_MS + COMMAND_AHEAD_MS) else {
        panic!("the file reads")
    };
    assert_eq!(unsure, Some(10.0), "one sent by a clock ahead still counts");
    let Read::Known { unsure, .. } = read(&file, 11.0 + COMMAND_LIFETIME_MS + COMMAND_AHEAD_MS) else {
        panic!("the file reads")
    };
    assert_eq!(unsure, None, "no command from then can come any more");
}

#[test]
fn an_emptied_file_lost_its_commands_and_one_that_cannot_be_read_is_not_written_over() {
    let dir = ide_core::testing::Scratch::new("companion-ran-unreadable");
    let file = file_in(dir.path(), 1);
    std::fs::write(&file, b"").unwrap();
    assert_eq!(read(&file, 7.0), found_damaged(7.0));
    let note = unsure_note(&file);
    std::fs::remove_file(&note).unwrap();
    std::fs::create_dir(&note).unwrap();
    assert_eq!(read(&file, 8.0), Read::Unreadable, "a damage that cannot be noted");

    let mut ran = Ran::default();
    assert!(ran.keep_in(file.clone(), Read::Unreadable, 8.0).is_empty());
    assert!(ran.to_keep().is_none(), "nothing is written over it");
    assert_eq!(ran.take_blind(), Some(file.clone()));
    assert_eq!(ran.take_blind(), None, "one read at a time");
    std::fs::remove_dir(&note).unwrap();
    ran.keep_in(file.clone(), read(&file, 9.0), 9.0);
    assert!(ran.to_keep().is_some(), "read again, it is kept in");
}
