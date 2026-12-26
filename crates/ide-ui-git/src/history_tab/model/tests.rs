use ide_git::{Change, ChangedFile, Commit};

use super::*;

fn id(number: usize) -> CommitId {
    CommitId::parse(&format!("{number:040}")).unwrap()
}

/// The commits `numbers`, newest first; every one after 1 follows the one below it.
fn history(numbers: impl IntoIterator<Item = usize>, more: bool) -> FileHistory {
    let commit = |number: usize| FileCommit {
        commit: Commit {
            hash: id(number),
            parents: vec![],
            subject: format!("commit {number}"),
            body: String::new(),
            author_name: "Ann".into(),
            author_email: String::new(),
            author_time: 0,
            refs: vec![],
        },
        file: ChangedFile {
            path: "a.rs".into(),
            change: Change::Modified,
            from: None,
        },
        in_head: true,
    };
    FileHistory {
        path: "a.rs".into(),
        commits: numbers.into_iter().map(commit).collect(),
        more,
    }
}

fn chosen(versions: &Versions) -> Option<CommitId> {
    versions.chosen().map(|c| c.commit.hash.clone())
}

#[test]
fn the_newest_commit_is_chosen_at_first_unless_the_tab_opened_for_another() {
    let mut versions = Versions::default();
    assert!(versions.take(history([3, 2, 1], false)));
    assert_eq!((versions.rows(), chosen(&versions)), (3, Some(id(3))));
    let mut opened = Versions::default();
    opened.choose(id(2));
    opened.take(history([3, 2, 1], false));
    assert_eq!(opened.chosen_row(), Some(1));
    let mut elsewhere = Versions::default();
    elsewhere.choose(id(9));
    elsewhere.take(history([3, 2, 1], false));
    assert_eq!(
        chosen(&elsewhere),
        Some(id(3)),
        "the history does not hold the asked one"
    );
}

fn found(history: FileHistory, limit: usize, sought: Option<CommitId>) -> Option<Found> {
    Some(Found::History {
        root: "/r".into(),
        basis: Basis {
            head: None,
            limit,
            former: None,
        },
        history,
        sought,
    })
}

#[test]
fn a_commit_below_the_pages_on_view_is_chosen_once_a_read_reached_it() {
    let mut state = State::default();
    state.take(found(history((401..=500).rev(), true), PAGE, None));
    assert!(state.versions.choose(id(450)));
    assert!(!state.versions.choose(id(120)));
    assert_eq!(
        chosen(&state.versions),
        Some(id(450)),
        "the diff on view stays meanwhile"
    );
    state.take(found(history((401..=500).rev(), true), PAGE, None));
    assert_eq!(
        state.versions.sought(),
        Some(&id(120)),
        "a read of before looked for nothing"
    );
    state.take(found(history((101..=500).rev(), true), 4 * PAGE, Some(id(120))));
    assert_eq!(
        (chosen(&state.versions), state.versions.sought()),
        (Some(id(120)), None)
    );
    assert_eq!(state.versions.limit(), 4 * PAGE, "later reads keep the commits on view");
}

#[test]
fn a_commit_the_history_lacks_leaves_the_choice_and_one_of_the_user_ends_the_search() {
    let mut state = State::default();
    state.take(found(history([3, 2, 1], false), PAGE, None));
    state.versions.pick(1);
    state.versions.choose(id(9));
    state.take(found(history([3, 2, 1], false), PAGE, Some(id(9))));
    assert_eq!((chosen(&state.versions), state.versions.sought()), (Some(id(2)), None));
    state.versions.choose(id(9));
    assert_eq!(state.versions.pick(2), Choice::Commit);
    assert_eq!(state.versions.sought(), None);
}

#[test]
fn the_choice_follows_its_commit_as_new_ones_come_and_falls_back_as_it_goes() {
    let mut versions = Versions::default();
    versions.take(history([2, 1], false));
    assert_eq!(versions.pick(1), Choice::Commit);
    assert_eq!(versions.pick(1), Choice::Nothing, "it is chosen already");
    assert!(versions.take(history([3, 2, 1], false)));
    assert_eq!((versions.chosen_row(), chosen(&versions)), (Some(2), Some(id(1))));
    assert!(!versions.take(history([3, 2, 1], false)), "the same rows");
    versions.take(history([4], false));
    assert_eq!(chosen(&versions), Some(id(4)));
}

#[test]
fn the_row_for_the_next_page_asks_for_it_once_and_its_first_commit_takes_the_choice() {
    let mut versions = Versions::default();
    assert_eq!(versions.limit(), PAGE);
    versions.take(history((51..=150).rev(), true));
    assert_eq!(versions.rows(), PAGE + 1);
    assert!(versions.commit(PAGE).is_none());
    assert_eq!(versions.pick(PAGE), Choice::More);
    assert_eq!(versions.pick(PAGE), Choice::Nothing, "it is under way");
    assert_eq!(versions.limit(), 2 * PAGE);
    assert_eq!(
        chosen(&versions),
        Some(id(150)),
        "the diff stays until the page is there"
    );
    versions.take(history((52..=151).rev(), true));
    assert!(versions.awaits_page(), "a read of before the choice brings no page");
    versions.take(history((1..=150).rev(), false));
    assert_eq!((versions.rows(), versions.chosen_row()), (150, Some(PAGE)));
}

#[test]
fn a_commit_chosen_while_the_page_is_read_stays_chosen() {
    let mut versions = Versions::default();
    versions.take(history((51..=150).rev(), true));
    versions.pick(PAGE);
    assert_eq!(versions.pick(4), Choice::Commit);
    versions.take(history((1..=150).rev(), false));
    assert_eq!(versions.chosen_row(), Some(4));
}

#[test]
fn a_page_that_did_not_come_can_be_asked_for_again() {
    let mut versions = Versions::default();
    versions.take(history((51..=150).rev(), true));
    versions.pick(PAGE);
    versions.page_failed();
    assert_eq!(versions.limit(), PAGE);
    assert_eq!(versions.pick(PAGE), Choice::More);
}

#[test]
fn a_history_without_commits_has_no_rows_and_no_choice() {
    let mut versions = Versions::default();
    assert!(versions.take(history([], false)), "its path is known now");
    assert_eq!((versions.rows(), versions.chosen_row()), (0, None));
    assert_eq!(versions.pick(0), Choice::Nothing);
}

#[test]
fn a_read_knows_what_the_list_was_read_from_until_the_source_changes() {
    let trusted = || {
        let at = crate::work::At {
            policy: ide_git::Policy::Trusted,
            place: ide_git::Where::Here,
        };
        at.source(Path::new("/r"))
    };
    let basis = Basis {
        head: Some(id(2)),
        limit: PAGE,
        former: None,
    };
    let mut state = State::default();
    let (ticket, known) = state.begin_read(trusted()).unwrap();
    assert_eq!(known, None);
    assert!(state.begin_read(trusted()).is_none(), "one read at a time");
    assert_eq!(state.end_read(&ticket, trusted()), Ended::Current { again: true });
    assert!(state.take(Some(Found::History {
        root: "/r".into(),
        basis: basis.clone(),
        history: history([2, 1], false),
        sought: None,
    })));
    assert_eq!((state.root(), state.path()), (Some(Path::new("/r")), Path::new("a.rs")));
    let (ticket, known) = state.begin_read(trusted()).unwrap();
    assert_eq!(known, Some(basis));
    assert_eq!(state.end_read(&ticket, trusted()), Ended::Current { again: false });
    assert!(!state.take(Some(Found::Same)));
    let (_, known) = state.begin_read(Source::default()).unwrap();
    assert_eq!(known, None, "under another trust nothing is known");
}

#[test]
fn a_history_that_begins_outside_the_branch_has_a_tab_of_its_own() {
    let file = Path::new("/r/a.rs");
    assert_ne!(key(file, None), key(file, Some(&id(1))));
    assert_ne!(key(file, None), key(Path::new("/r/b.rs"), None));
}
