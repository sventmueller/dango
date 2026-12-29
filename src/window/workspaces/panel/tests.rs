use super::*;

/// The host of a panel whose window closed while it was still asked.
fn gone() -> Owner {
    Owner(Weak::default())
}

#[test]
fn a_panel_of_a_closed_window_lists_nothing_and_names_nothing() {
    let owner = gone();
    let id = WorkspaceId::new(7);
    assert!(owner.pinned().is_none());
    assert!(owner.rows().is_empty());
    assert!(owner.sections().is_empty());
    assert!(owner.name(id).is_none());
    assert!(owner.member(id).is_none());
    assert!(owner.unopened(id).is_none());
}

#[test]
fn a_panel_of_a_closed_window_changes_nothing() {
    let owner = gone();
    let id = WorkspaceId::new(7);
    owner.show_pinned();
    owner.show(id);
    owner.rename(id, "New");
    owner.move_to(id, 0);
    owner.remove(id);
    owner.revoke_trust(id);
    owner.add_server();
    owner.create_on("dev@one");
    owner.show_kept("dev@one");
    assert!(!owner.keeps("dev@one"));
    owner.remove_server("dev@one");
    owner.open(PathBuf::from("/no/such/folder"));
    owner.open_remote();
    for action in [
        RemoteAction::Reconnect,
        RemoteAction::Disconnect,
        RemoteAction::Edit,
        RemoteAction::Server,
    ] {
        owner.connection(id, action);
    }
    assert!(owner.rows().is_empty());
}
