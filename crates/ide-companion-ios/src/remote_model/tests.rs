use ide_companion::{FilePreview, FolderList, Outcome, to_json};

use super::*;

/// What iCloud holds once the Mac answered with `outcome`.
fn receipt(outcome: Outcome, unclear: bool, detail: Option<Detail>) -> Found {
    let receipt = Receipt {
        command: "c".into(),
        outcome,
        at: 1,
        unclear,
    };
    Found::of(Some(&to_json(&receipt)), detail)
}

fn preview(local: Option<PathBuf>) -> Detail {
    Detail::Preview(FilePreview {
        path: "a.png".into(),
        local,
        ..FilePreview::default()
    })
}

fn folders() -> Detail {
    Detail::Folders(FolderList {
        folder: "/srv".into(),
        shown: "/srv".into(),
        parent: None,
        folders: Vec::new(),
    })
}

fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("remote-{name}-{}", std::process::id()))
}

/// Whether the app answers on the Mac, where that must not matter.
fn never() -> Option<bool> {
    panic!("the answer does not depend on it")
}

#[test]
fn the_looks_get_rarer_and_go_on() {
    assert!(pause(0) < pause(1) && pause(1) < pause(2));
    assert_eq!(pause(2), pause(99));
}

#[test]
fn a_receipt_answers_at_once() {
    let done = receipt(Outcome::Done, false, Some(folders()));
    assert_eq!(settle(Ok(done), Duration::ZERO, never), Some(Ok(Some(folders()))));
    let no = receipt(Outcome::Refused("no".into()), false, None);
    assert_eq!(
        settle(Ok(no), Duration::ZERO, never),
        Some(Err(Failure::Refused("no".into())))
    );
    let unsure = receipt(Outcome::Refused("restarted".into()), true, None);
    assert_eq!(
        settle(Ok(unsure), Duration::ZERO, never),
        Some(Err(Failure::Unclear("restarted".into())))
    );
}

#[test]
fn a_receipt_of_a_newer_mac_leaves_open_what_became_of_the_command() {
    let found = Found::of(Some(r#"{"command":"c","outcome":{"postponed":3},"at":1}"#), None);
    assert_eq!(found, Found::Unreadable);
    let answer = settle(Ok(found), Duration::ZERO, never);
    assert!(
        matches!(answer, Some(Err(Failure::Unclear(_)))),
        "it must not read as a silent Mac"
    );
}

#[test]
fn a_sleeping_mac_is_given_up_sooner_than_one_nobody_knows_of() {
    let nothing = |waited: Duration, reachable: Option<bool>| settle(Ok(Found::of(None, None)), waited, || reachable);
    assert_eq!(nothing(Duration::from_secs(3), Some(false)), None);
    assert!(matches!(
        nothing(Duration::from_secs(5), Some(false)),
        Some(Err(Failure::Lost(_)))
    ));
    assert_eq!(nothing(Duration::from_secs(5), Some(true)), None);
    assert_eq!(nothing(Duration::from_secs(29), None), None);
    assert!(matches!(
        nothing(Duration::from_secs(30), Some(true)),
        Some(Err(Failure::Lost(_)))
    ));
}

#[test]
fn a_failed_read_is_tried_again_and_then_blames_icloud() {
    let offline = || CloudError::CloudKit {
        code: 4,
        description: "offline".into(),
    };
    let failed = |waited: Duration| settle(Err(offline()), waited, never);
    assert_eq!(failed(Duration::from_secs(10)), None);
    let last = failed(Duration::from_secs(30));
    assert!(matches!(last, Some(Err(Failure::Lost(why))) if why.contains("offline")));
}

#[test]
fn a_command_that_failed_directly_goes_over_icloud_only_when_that_may_help() {
    assert_eq!(given_up(Failed::ICloud), None);
    assert!(matches!(given_up(Failed::TooOld), Some(Failure::Refused(_))));
    let no = Failed::Refused("no".into());
    assert_eq!(given_up(no), Some(Failure::Refused("no".into())));
    assert_eq!(given_up(Failed::Silent("asleep")), Some(Failure::Lost("asleep".into())));
}

#[test]
fn a_preview_that_came_directly_brings_its_file_or_icloud_has_to() {
    let answered = |asset: &str| Answered {
        outcome: Outcome::Done,
        detail: Some(preview(None)),
        asset: Some(asset.into()),
        unclear: false,
    };
    let file = temporary("inline");
    let whole = with_file(answered("YWJj"), &file);
    assert_eq!(std::fs::read(&file).ok(), Some(b"abc".to_vec()));
    assert_eq!(direct(whole, true), Some(Ok(Some(preview(Some(file.clone()))))));
    discard(Some(preview(Some(file.clone()))));
    assert!(!file.exists());

    let broken = with_file(answered("not base64"), &file);
    assert_eq!(direct(broken.clone(), true), None);
    assert_eq!(direct(broken, false), Some(Ok(Some(preview(None)))));
}

#[test]
fn a_refused_detail_leaves_no_file_behind() {
    let file = temporary("refused");
    std::fs::write(&file, b"abc").expect("the temporary folder takes files");
    let answered = Answered {
        outcome: Outcome::Refused("no".into()),
        detail: Some(preview(Some(file.clone()))),
        asset: None,
        unclear: false,
    };
    assert_eq!(direct(answered, true), Some(Err(Failure::Refused("no".into()))));
    assert!(!file.exists());
}

#[test]
fn a_large_detail_is_read_from_its_file() {
    let path = PathBuf::from("/nowhere/detail");
    let whole = |_: &Path| Ok(to_json(&folders()).into_bytes());
    assert_eq!(with_asset(None, Some(path.clone()), whole), Some(folders()));
    let gone = |_: &Path| Err(io::Error::other("gone"));
    let detail = with_asset(None, Some(path.clone()), gone);
    assert!(readable(Ok(detail)).is_err_and(|why| !why.reason().is_empty()));
    let unread = |_: &Path| -> io::Result<Vec<u8>> { panic!("a preview's file is shown as it is") };
    let shown = with_asset(Some(preview(None)), Some(path.clone()), unread);
    assert_eq!(file(shown.as_ref()), Some(path.as_path()));
    assert_eq!(with_asset(Some(folders()), None, unread), Some(folders()));
    let asleep = || Failure::Lost("asleep".into());
    assert_eq!(readable(Err(asleep())), Err(asleep()));
}

#[test]
fn the_demo_opens_one_of_its_terminals() {
    let workspace = (Demo.workspaces().into_iter())
        .map(|workspace| workspace.id)
        .find(|id| Demo.sessions(id).iter().any(|session| session.kind == Kind::Terminal))
        .expect("the demo has a terminal");
    let action = Action::NewTerminal {
        workspace,
        command: None,
    };
    assert!(matches!(demo_answer(&action), Some(Detail::Text(tail)) if tail.session.is_some()));
    assert_eq!(demo_answer(&Action::Fetch(Want::Git { workspace: "w".into() })), None);
}
