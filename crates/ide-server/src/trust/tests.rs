use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::Hub;
use crate::cloud::snapshot::tests::claude_stand_in;

/// A hub with the folders `listed` and `other` of the scratch folder, the first on its list, trusted or not.
pub(crate) fn hub(trusted: bool) -> (ide_core::testing::Scratch, Arc<Hub>, PathBuf, PathBuf) {
    let dir = ide_core::testing::Scratch::new("session-trust");
    let root = std::fs::canonicalize(dir.path()).expect("resolves");
    let (listed, other) = (root.join("listed"), root.join("other"));
    std::fs::create_dir_all(listed.join("below")).expect("made");
    std::fs::create_dir(&other).expect("made");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(&listed, trusted);
    (dir, hub, listed, other)
}

/// How a launch in `folder` whose client says that it is trusted runs, `None` where it is refused.
fn settled(hub: &Hub, folder: &Path, here: bool) -> Option<(bool, bool)> {
    let mut launch = claude_stand_in(folder);
    launch.trusted = true;
    launch.checkpoints = true;
    settle(hub.tabs(), &mut launch, here).ok()?;
    Some((launch.trusted, launch.checkpoints))
}

#[test]
fn nothing_starts_in_a_listed_folder_the_user_does_not_trust_whoever_asks() {
    let (_dir, hub, listed, _) = hub(false);
    for here in [true, false] {
        assert_eq!(settled(&hub, &listed, here), None);
        assert_eq!(settled(&hub, &listed.join("below"), here), None, "nor below it");
    }
}

#[test]
fn a_session_gets_no_more_trust_than_its_listed_folder_has() {
    let (_dir, hub, listed, _) = hub(true);
    for here in [true, false] {
        assert_eq!(settled(&hub, &listed, here), Some((true, true)));
    }
    let mut launch = claude_stand_in(&listed);
    launch.trusted = false;
    assert_eq!(settle(hub.tabs(), &mut launch, true), Ok(()));
    assert!(!launch.trusted, "a client may ask for less");
}

#[test]
fn a_folder_that_only_lets_work_run_starts_it_untrusted() {
    let (_dir, hub, listed, _) = hub(false);
    hub.tabs().let_run_for_test(&listed);
    for here in [true, false] {
        assert_eq!(
            settled(&hub, &listed, here),
            Some((false, false)),
            "as a tab there does"
        );
    }
}

#[test]
fn only_a_client_on_this_machine_speaks_for_a_folder_the_server_does_not_list() {
    let (_dir, hub, _, other) = hub(true);
    assert_eq!(settled(&hub, &other, true), Some((true, true)));
    assert_eq!(settled(&hub, &other, false), None, "a paired device does not");
}

#[test]
fn only_a_folder_on_no_list_rests_on_the_word_of_a_client() {
    let (_dir, hub, listed, other) = hub(true);
    assert!(is_unknown(hub.tabs(), &other) && !is_unknown(hub.tabs(), &listed));
}
