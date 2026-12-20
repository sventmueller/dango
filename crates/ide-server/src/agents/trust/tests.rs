use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::cloud::snapshot::tests::claude_stand_in;

/// A hub with the folders `listed` and `other` of the scratch folder, the first on its list, trusted or not.
fn hub(trusted: bool) -> (ide_core::testing::Scratch, Arc<Hub>, PathBuf, PathBuf) {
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
    settle(hub, &mut launch, here).ok()?;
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
    assert_eq!(settle(&hub, &mut launch, true), Ok(()));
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
fn an_agent_that_starts_again_has_the_trust_its_folder_has_by_then() {
    let (_dir, hub, listed, other) = hub(true);
    let asks = |folder: &Path, vouched| gate(Arc::downgrade(&hub), folder.to_path_buf(), vouched)();
    assert_eq!(asks(&listed, false), Ok(true));
    let id = hub.tabs().kept().workspaces[0].id.clone();
    let client = crate::tabs::owned::Asker::client();
    hub.tabs().set_trusted(&id, false, &client).expect("taken back");
    assert!(asks(&listed, false).is_err() && asks(&listed, true).is_err());
    hub.tabs().let_run_for_test(&listed);
    assert_eq!(asks(&listed, false), Ok(false));
    assert!(is_unknown(&hub, &other) && !is_unknown(&hub, &listed));
    assert_eq!(asks(&other, true), Ok(true), "its client's word still counts");
    assert!(asks(&other, false).is_err());
}
