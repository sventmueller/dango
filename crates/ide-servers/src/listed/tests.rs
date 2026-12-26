use super::*;

/// Asks the disk itself, as a test has the time.
#[derive(Default)]
struct Real;

impl Resolve for Real {
    fn resolve(&self, folder: &Path) -> PathBuf {
        folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
    }
}

fn lists() -> Lists<Real> {
    Lists::default()
}

fn entry(id: &str, folder: &str) -> WorkspaceEntry {
    WorkspaceEntry {
        id: id.to_owned(),
        folder: PathBuf::from(folder),
        name: id.to_owned(),
        shown: folder.to_owned(),
        trusted: false,
        trusted_by: None,
    }
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_moved_workspace_goes_before_its_new_neighbour_or_after_the_one_before() {
    let list = ids(&["a", "b", "c", "d"]);
    assert_eq!(
        place(&list, "d", Some("a"), Some("b")),
        Some(1),
        "before b among a, b, c"
    );
    assert_eq!(place(&list, "a", Some("c"), None), Some(2), "after c, before d");
    assert_eq!(place(&list, "b", None, Some("a")), Some(0));
    assert_eq!(
        place(&list, "b", None, None),
        Some(3),
        "without listed neighbours it goes last"
    );
    assert_eq!(
        place(&list, "x", None, Some("a")),
        None,
        "one the server does not list stays"
    );
    assert_eq!(
        place(&list, "b", Some("gone"), Some("also gone")),
        Some(3),
        "neighbours the list no longer holds count as none"
    );
}

#[test]
fn the_list_keeps_what_the_server_gave_and_names_what_went() {
    let lists = lists();
    let first = WorkspaceList {
        revision: 3,
        workspaces: vec![entry("a", "/no/such/a"), entry("b", "/no/such/b")],
    };
    assert!(lists.replace(first).is_empty());
    assert_eq!(lists.revision(), 3);
    let second = WorkspaceList {
        revision: 4,
        workspaces: vec![entry("b", "/no/such/b"), entry("c", "/no/such/c")],
    };
    let gone = lists.replace(second);
    assert_eq!(gone, vec![entry("a", "/no/such/a")]);
    assert_eq!(
        lists.entry_of(&PathBuf::from("/no/such/c")).map(|e| e.id),
        Some("c".to_owned())
    );
    assert!(lists.entry_of(&PathBuf::from("/no/such/a")).is_none());
}

#[test]
fn a_change_the_server_answered_shows_before_its_list_does() {
    let lists = lists();
    lists.note(entry("a", "/no/such/a"));
    let mut renamed = entry("a", "/no/such/a");
    renamed.name = "Renamed".to_owned();
    lists.note(renamed);
    assert_eq!(lists.entries().len(), 1, "noted once");
    assert_eq!(lists.entry("a").map(|e| e.name), Some("Renamed".to_owned()));
    lists.forget("a");
    assert!(lists.entries().is_empty());
}

#[test]
fn a_folder_is_found_as_the_server_resolved_it() {
    let dir = ide_core::testing::Scratch::new("listed-resolved");
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let real = std::fs::canonicalize(&folder).unwrap();
    let lists = lists();
    lists.note(entry("w", &real.to_string_lossy()));
    let through_dot = folder.join(".");
    assert_eq!(lists.entry_of(&through_dot).map(|e| e.id), Some("w".to_owned()));
}

#[test]
fn a_folder_being_opened_is_known_by_any_of_its_paths() {
    let dir = ide_core::testing::Scratch::new("listed-opening");
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let lists = lists();
    lists.open(lists.resolved(&folder));
    assert!(lists.is_opening(&folder.join(".")));
    assert!(!lists.is_opening(dir.path()));
    lists.opened(&lists.resolved(&folder));
    assert!(!lists.is_opening(&folder));
}

#[test]
fn a_row_keeps_its_id_and_leads_back_to_its_workspace() {
    let lists = lists();
    lists.note(entry("a", "/no/such/a"));
    let row = lists.row_id("a");
    assert!(row >= FIRST_ROW, "far from the windows' ids");
    assert_eq!(lists.row_id("a"), row, "the same while the app runs");
    assert_ne!(lists.row_id("b"), row);
    assert_eq!(lists.of_row(row).map(|e| e.id), Some("a".to_owned()));
    let server = lists.row_id("box\nw1");
    assert_eq!(lists.row_key(server).as_deref(), Some("box\nw1"));
    assert!(
        lists.of_row(server).is_none(),
        "an added server's workspace is not this Mac's"
    );
}

#[test]
fn without_a_list_read_once_every_window_of_the_last_run_comes_back() {
    let lists = lists();
    assert!(
        !lists.leaves_out(Path::new("/no/such/a")),
        "nothing read, nothing left out"
    );
    assert!(lists.start_migrating() && !lists.start_migrating());
    lists.stop_migrating(true);
    assert!(
        !lists.leaves_out(Path::new("/no/such/a")),
        "a list never read leaves nothing out"
    );
    lists.replace(WorkspaceList {
        revision: 1,
        workspaces: vec![entry("b", "/no/such/b")],
    });
    assert!(
        lists.leaves_out(Path::new("/no/such/a")),
        "removed while the app did not run"
    );
    assert!(!lists.leaves_out(Path::new("/no/such/b")));
}

#[test]
fn an_empty_first_list_is_a_server_that_lost_its_state_and_a_later_one_is_not() {
    let list = |revision, ids: &[&str]| WorkspaceList {
        revision,
        workspaces: ids.iter().map(|id| entry(id, &format!("/no/such/{id}"))).collect(),
    };
    let lists = lists();
    lists.connected(true);
    assert!(lists.is_live());
    let taken = lists.take(list(1, &["a", "b"]));
    assert!(taken.first && taken.gone.is_empty() && !taken.lost);
    let taken = lists.take(list(2, &[]));
    assert_eq!(taken.gone.len(), 2);
    assert!(!taken.first && !taken.lost, "another client removed them");
    lists.take(list(3, &["a"]));
    lists.disconnected();
    assert!(!lists.is_live());
    lists.connected(true);
    let taken = lists.take(list(1, &[]));
    assert!(taken.first && taken.lost);
    assert_eq!(taken.gone, [entry("a", "/no/such/a")]);
}

#[test]
fn names_given_while_the_server_answers_go_one_at_a_time_and_only_the_last() {
    let lists = lists();
    lists.note(entry("a", "/no/such/a"));
    assert!(lists.rename("a", "One"));
    assert!(!lists.rename("a", "Two"));
    assert!(!lists.rename("a", "Three"));
    assert_eq!(lists.entry("a").map(|entry| entry.name).as_deref(), Some("Three"));
    assert_eq!(lists.renamed("a").as_deref(), Some("Three"));
    assert_eq!(lists.renamed("a"), None);
    assert!(lists.rename("a", "Four"), "nothing is on its way anymore");
}

#[test]
fn the_others_are_the_listed_workspaces_no_window_shows() {
    let lists = lists();
    lists.note(entry("a", "/no/such/a"));
    lists.note(entry("b", "/no/such/b"));
    let ids = |shown: &[&str]| -> Vec<String> {
        let others = lists.others(shown.iter().map(PathBuf::from));
        others.into_iter().map(|entry| entry.id).collect()
    };
    assert_eq!(ids(&["/no/such/a", "/elsewhere"]), ["b"]);
    assert_eq!(ids(&[]), ["a", "b"]);
}

#[test]
fn a_list_overtaken_by_a_newer_one_removes_nothing() {
    let lists = lists();
    let list = |revision, names: &[&str]| WorkspaceList {
        revision,
        workspaces: names
            .iter()
            .map(|name| entry(name, &format!("/no/such/{name}")))
            .collect(),
    };
    lists.connected(true);
    lists.take(list(1, &["a"]));
    lists.take(list(3, &["a", "new"]));
    assert!(lists.take(list(2, &["a"])).gone.is_empty());
    assert_eq!(lists.entries().len(), 2);
    assert_eq!(lists.revision(), 3);
}

#[test]
fn a_workspace_noted_since_the_list_was_read_stays_until_a_newer_list_lacks_it() {
    let lists = lists();
    let list = |revision, names: &[&str]| WorkspaceList {
        revision,
        workspaces: names
            .iter()
            .map(|name| entry(name, &format!("/no/such/{name}")))
            .collect(),
    };
    lists.connected(true);
    lists.take(list(1, &["a"]));
    lists.note(entry("new", "/no/such/new"));
    assert!(lists.take(list(1, &["a"])).gone.is_empty());
    assert_eq!(lists.entries().len(), 2);
    assert_eq!(lists.take(list(3, &["a"])).gone, [entry("new", "/no/such/new")]);
}
