use std::path::PathBuf;

use super::*;
use crate::server_workspaces::Failure;

fn entry(id: &str) -> WorkspaceEntry {
    WorkspaceEntry {
        id: id.to_owned(),
        folder: PathBuf::from(format!("/srv/{id}")),
        name: id.to_owned(),
        shown: format!("~/{id}"),
        trusted: false,
        trusted_by: None,
    }
}

#[test]
fn a_made_workspace_is_handed_on_and_a_failure_shows_none() {
    assert_eq!(created(Ok(Reply::Workspace(entry("a")))), Some(entry("a")));
    assert!(created(Ok(Reply::Done)).is_none(), "an answer of another call");
    assert!(created(Err(Failure::Unreachable)).is_none());
}
