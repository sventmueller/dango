use std::time::{Duration, UNIX_EPOCH};

use serde_json::json;

use crate::manage::{
    CredentialKind, McpStatus, PluginSource, PluginState, credentials, generated, mcp_servers, plugins, revert,
    saved_permissions, server_info, session, session_page, skills,
};

#[test]
fn generated_text_and_the_server_read_whole_and_partial() {
    assert!(generated(json!({"data": {"text": 1}})).is_err());
    assert!(generated(json!({"data": "text"})).is_err());
    let info = server_info(json!({"version": "1.2", "pid": 7, "urls": ["http://a", 2, "http://b"]})).unwrap();
    assert_eq!((info.version.as_str(), info.pid), ("1.2", 7));
    assert_eq!(info.urls, ["http://a", "http://b"]);
    let odd = server_info(json!({"version": "1.2", "pid": -1, "urls": "http://a"})).unwrap();
    assert_eq!((odd.pid, odd.urls.len()), (0, 0));
    assert!(server_info(json!({"version": 1})).is_err());
    assert!(server_info(json!(["1.2"])).is_err());
}

#[test]
fn an_mcp_server_needs_a_name_and_a_status_object() {
    let servers = mcp_servers(json!({"data": [
        {"name": "a", "status": {"status": "failed", "error": 3}},
        {"name": "b", "status": "connected"},
        {"name": "c", "status": {"error": "why"}},
        {"status": {"status": "connected"}},
        "d",
        {"name": "e", "title": 1, "status": {"status": "disabled"}}]}))
    .unwrap();
    let read: Vec<_> = servers
        .iter()
        .map(|s| (s.name.as_str(), s.title.clone(), s.status.clone()))
        .collect();
    assert_eq!(
        read,
        [
            ("a", None, McpStatus::Failed(String::new())),
            ("e", None, McpStatus::Disabled)
        ]
    );
    assert!(mcp_servers(json!({"data": {"name": "a"}})).is_err());
    assert!(mcp_servers(json!({"data": null})).is_err());
}

#[test]
fn a_stored_session_reads_whole_and_partial() {
    let full = session(
        json!({"data": {"id": "ses_1", "title": "", "fork": {"sessionID": "ses_0"},
        "time": {"created": 1500.0, "updated": 0}, "agent": "build", "cost": 2,
        "model": {"providerID": "p", "id": "m"}, "location": {"directory": "/w"}}}),
    )
    .unwrap();
    assert_eq!((full.title, full.parent.as_deref()), (None, Some("ses_0")));
    assert_eq!(full.created, Some(UNIX_EPOCH + Duration::from_millis(1500)));
    assert_eq!(full.updated, None, "a time of 0 is none");
    assert_eq!(full.cost, 2.0);
    assert_eq!(full.model.unwrap().id(), "p/m");
    assert_eq!(full.directory, std::path::Path::new("/w"));
    let parented = session(json!({"data": {"id": "s", "parentID": "a", "fork": {"sessionID": "b"}}})).unwrap();
    assert_eq!(parented.parent.as_deref(), Some("a"));
    let odd = session(
        json!({"data": {"id": "s", "parentID": 1, "fork": "b", "time": [1, 2], "cost": "1",
        "model": "p/m", "location": {"directory": 1}}}),
    )
    .unwrap();
    assert_eq!((odd.parent, odd.created, odd.cost, odd.model), (None, None, 0.0, None));
    assert_eq!(odd.directory, std::path::PathBuf::new());
    assert!(session(json!({"data": {"title": "t"}})).is_err());
    assert!(session(json!({"data": ["s"]})).is_err());
    assert!(session(json!({})).is_err());
}

#[test]
fn a_page_of_sessions_needs_its_list() {
    let page = session_page(json!({"data": [{"id": "a"}, 1, {"title": "b"}], "cursor": {"next": 2}})).unwrap();
    assert_eq!(page.sessions.len(), 1);
    assert_eq!(page.next_cursor, None);
    let last = session_page(json!({"data": [], "cursor": null})).unwrap();
    assert!(last.sessions.is_empty() && last.next_cursor.is_none());
    assert!(session_page(json!({"data": {"id": "a"}})).is_err());
}

#[test]
fn a_revert_needs_its_message_and_keeps_files_with_a_name() {
    let staged = revert(json!({"data": {"messageID": "msg_1", "files": [
        {"file": "a.rs", "patch": "@@", "additions": 2, "deletions": 1.5, "status": "modified"},
        {"patch": "@@"}, "b.rs", {"file": "c.rs", "additions": -1}]}}))
    .unwrap();
    assert_eq!(staged.message_id, "msg_1");
    let files: Vec<_> = staged
        .files
        .iter()
        .map(|f| (f.file.as_str(), f.additions, f.deletions))
        .collect();
    assert_eq!(files, [("a.rs", 2, 0), ("c.rs", 0, 0)]);
    assert_eq!(staged.files[1].status, "");
    let bare = revert(json!({"data": {"messageID": "m", "files": {"file": "a"}}})).unwrap();
    assert!(bare.files.is_empty());
    assert!(revert(json!({"data": null})).is_err());
    assert!(revert(json!({"data": {"messageID": 1}})).is_err());
}

#[test]
fn a_credential_needs_its_id_integration_and_kind() {
    let creds = credentials(json!({"data": [
        {"id": "a", "integrationID": "x", "active": "yes", "value": {"type": "oauth"}},
        {"id": "b", "integrationID": "x", "value": {"type": "aws"}, "label": 2},
        {"id": "c", "integrationID": "x", "value": "key"},
        {"id": "d", "value": {"type": "key"}}]}))
    .unwrap();
    let read: Vec<_> = creds
        .iter()
        .map(|c| (c.id.as_str(), c.active, c.kind, c.label.as_str()))
        .collect();
    assert_eq!(
        read,
        [
            ("a", false, CredentialKind::OAuth, ""),
            ("b", false, CredentialKind::External, "")
        ]
    );
}

#[test]
fn saved_permissions_and_skills_read_partial_entries() {
    let saved = saved_permissions(json!({"data": [{"id": "a", "action": "edit", "time": "1"},
        {"id": "b", "action": 1}]}))
    .unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].created, saved[0].resource.as_str()), (None, ""));
    assert!(saved_permissions(json!({"data": "x"})).is_err());
    let read = skills(json!({"data": [{"id": "s", "name": "n", "description": ""}, {"id": "t"}, []]})).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(
        (read[0].description.clone(), read[0].path.clone()),
        (None, std::path::PathBuf::new())
    );
}

#[test]
fn a_plugin_needs_a_source_and_a_state_object() {
    let read = plugins(json!({"data": [
        {"source": {"type": "package", "target": "t", "outdated": "yes"}, "state": {"status": "active"}},
        {"source": {"type": "package"}, "state": {"status": "active"}},
        {"source": "builtin", "state": {"status": "active"}},
        {"source": {"type": "local", "path": "/p"}, "state": null},
        {"source": {"type": "sdk"}, "state": {"status": 1}},
        {"source": {"type": "sdk"}, "state": {"status": "failed", "error": 2}},
        {"id": 1, "source": {"type": 1}, "state": {"status": "active"}}]}))
    .unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(
        read[0].source,
        PluginSource::Package {
            target: "t".into(),
            version: None,
            outdated: false,
            updating: false
        }
    );
    assert_eq!(
        (read[1].id.clone(), read[1].state.clone()),
        (None, PluginState::Failed(String::new()))
    );
}
