use std::path::PathBuf;

use ide_server::CallError;
use ide_wire::{Reply, WorkspaceEntry, WorkspaceList};

use super::change::place;
use super::*;

fn entry(id: &str, folder: &str) -> WorkspaceEntry {
    WorkspaceEntry {
        id: id.to_owned(),
        folder: PathBuf::from(folder),
        name: id.to_owned(),
        shown: folder.to_owned(),
        trusted: false,
        trusted_on_phone: false,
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
    let lists = Lists::default();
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
    let lists = Lists::default();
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
    let lists = Lists::default();
    lists.note(entry("w", &real.to_string_lossy()));
    let through_dot = folder.join(".");
    assert_eq!(lists.entry_of(&through_dot).map(|e| e.id), Some("w".to_owned()));
}

#[test]
fn a_folder_being_opened_is_known_by_any_of_its_paths() {
    let dir = ide_core::testing::Scratch::new("listed-opening");
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let lists = Lists::default();
    lists.opening.borrow_mut().insert(resolved(&folder));
    assert!(lists.is_opening(&folder.join(".")));
    assert!(!lists.is_opening(dir.path()));
}

#[test]
fn a_row_keeps_its_id_and_leads_back_to_its_workspace() {
    let lists = Lists::default();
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
fn a_refusal_carries_the_servers_reason_and_a_lost_server_is_unreachable() {
    let refused = asks::answer(Ok(Reply::Refused {
        reason: "no".to_owned(),
    }));
    assert_eq!(refused, Err(Failure::Refused("no".to_owned())));
    assert_eq!(
        asks::answer(Err(CallError::Refused("busy".to_owned()))),
        Err(Failure::Refused("busy".to_owned()))
    );
    assert_eq!(asks::answer(Err(CallError::Expired)), Err(Failure::Unreachable));
    assert_eq!(asks::answer(Err(CallError::Closed)), Err(Failure::Unreachable));
    assert_eq!(asks::answer(Ok(Reply::Done)), Ok(Reply::Done));
    assert_eq!(
        Failure::Unreachable.to_string(),
        splat_i18n::t("Der Server ist nicht erreichbar.")
    );
}

#[test]
fn without_a_list_read_once_every_window_of_the_last_run_comes_back() {
    let cx = AppContext::default();
    assert!(
        !left_out(&cx, &PathBuf::from("/no/such/a")),
        "nothing read, nothing left out"
    );
    cx.server_workspaces().migrated.set(true);
    assert!(
        !left_out(&cx, &PathBuf::from("/no/such/a")),
        "a list never read leaves nothing out"
    );
    cx.server_workspaces().replace(WorkspaceList {
        revision: 1,
        workspaces: vec![entry("b", "/no/such/b")],
    });
    assert!(
        left_out(&cx, &PathBuf::from("/no/such/a")),
        "removed while the app did not run"
    );
    assert!(!left_out(&cx, &PathBuf::from("/no/such/b")));
}

#[test]
fn without_a_server_the_list_is_read_only_and_reading_it_asks_nothing() {
    let cx = AppContext::default();
    assert!(!cx.server_workspaces().is_live());
    read(&cx);
    assert!(cx.server_workspaces().entries().is_empty());
    assert!(!heard(&cx, None), "a lost connection is the link's");
}
