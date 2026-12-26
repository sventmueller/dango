use std::path::PathBuf;

use super::*;

/// The tabs of a server with the folders `listed` and `other` of the scratch folder, the first on its list, trusted or not.
fn tabs(trusted: bool) -> (ide_core::testing::Scratch, Tabs, PathBuf, PathBuf) {
    let dir = ide_core::testing::Scratch::new("session-trust");
    let root = std::fs::canonicalize(dir.path()).expect("resolves");
    let (listed, other) = (root.join("listed"), root.join("other"));
    std::fs::create_dir_all(listed.join("below")).expect("made");
    std::fs::create_dir(&other).expect("made");
    let tabs = Tabs::default();
    tabs.list_for_test(&listed, trusted);
    (dir, tabs, listed, other)
}

/// The launch of a Claude in `folder`.
fn launch(folder: &Path) -> PortableLaunch {
    let path = ide_session::AgentPath::claude(folder.join("claude"));
    let launch = ide_session::Launch::new(path, folder, Vec::new(), ide_session::UserChoices::default());
    launch.portable().expect("crosses")
}

/// How a launch in `folder` whose client says that it is trusted runs, `None` where it is refused.
fn settled(tabs: &Tabs, folder: &Path, here: bool) -> Option<(bool, bool)> {
    let mut launch = launch(folder);
    launch.trusted = true;
    launch.checkpoints = true;
    settle(tabs, &mut launch, here).ok()?;
    Some((launch.trusted, launch.checkpoints))
}

#[test]
fn nothing_starts_in_a_listed_folder_the_user_does_not_trust_whoever_asks() {
    let (_dir, tabs, listed, _) = tabs(false);
    for here in [true, false] {
        assert_eq!(settled(&tabs, &listed, here), None);
        assert_eq!(settled(&tabs, &listed.join("below"), here), None, "nor below it");
    }
}

#[test]
fn a_session_gets_no_more_trust_than_its_listed_folder_has() {
    let (_dir, tabs, listed, _) = tabs(true);
    for here in [true, false] {
        assert_eq!(settled(&tabs, &listed, here), Some((true, true)));
    }
    let mut launch = launch(&listed);
    launch.trusted = false;
    assert_eq!(settle(&tabs, &mut launch, true), Ok(()));
    assert!(!launch.trusted, "a client may ask for less");
}

#[test]
fn a_folder_that_only_lets_work_run_starts_it_untrusted() {
    let (_dir, tabs, listed, _) = tabs(false);
    tabs.let_run_for_test(&listed);
    for here in [true, false] {
        assert_eq!(
            settled(&tabs, &listed, here),
            Some((false, false)),
            "as a tab there does"
        );
    }
}

#[test]
fn only_a_client_on_this_machine_speaks_for_a_folder_the_server_does_not_list() {
    let (_dir, tabs, _, other) = tabs(true);
    assert_eq!(settled(&tabs, &other, true), Some((true, true)));
    assert_eq!(settled(&tabs, &other, false), None, "a paired device does not");
}

#[test]
fn only_a_folder_on_no_list_rests_on_the_word_of_a_client() {
    let (_dir, tabs, listed, other) = tabs(true);
    assert!(is_unknown(&tabs, &other) && !is_unknown(&tabs, &listed));
}
