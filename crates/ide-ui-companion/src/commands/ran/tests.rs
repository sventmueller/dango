use ide_companion::Want;

use super::*;

fn stop(id: &str, sent: f64) -> Command {
    Command {
        id: id.into(),
        sent,
        action: Action::Stop { session: "s".into() },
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
    };
    assert_eq!(ran.begin(&fetch, 0.0), Begun::New);
    assert!(!ran.end("f1", &Ok(()), 0.0));
    assert_eq!(ran.begin(&fetch, AGAIN_AFTER_MS), Begun::Read);
    ran.keep_in(PathBuf::from("/nowhere"), Vec::new(), 0.0);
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
    before.keep_in(file.clone(), read(&file), 0.0);
    assert_eq!(before.begin(&stop("done", 0.0), 0.0), Begun::New);
    before.end("done", &Ok(()), 0.0);
    assert_eq!(before.begin(&stop("running", 0.0), 0.0), Begun::New);
    assert_eq!(before.begin(&stop("old", -COMMAND_LIFETIME_MS), 0.0), Begun::New);
    let (to, kept) = before.to_keep().unwrap();
    ide_core::atomic_write::write_json(&to, &kept).unwrap();
    let mut after = Ran::default();
    let owed = after.keep_in(file.clone(), read(&file), 1_000.0);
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
    before.keep_in(file.clone(), read(&file), 0.0);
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
        after.keep_in(file.clone(), read(&file), 1_000.0).is_empty(),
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

#[test]
fn a_damaged_file_is_put_aside_and_counts_as_empty() {
    let dir = ide_core::testing::Scratch::new("companion-ran-damaged");
    let file = file_in(dir.path(), 1);
    assert!(read(&file).is_empty(), "no file yet");
    std::fs::write(&file, b"{not json").unwrap();
    assert!(read(&file).is_empty());
    assert!(!file.exists());
    assert!(file.with_extension("damaged.json").exists());
}
