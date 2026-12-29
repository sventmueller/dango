use std::path::PathBuf;

use ide_server::Hub;
use ide_wire::ClientKind;

use super::*;

fn target(host: &str) -> Target {
    Target {
        host: host.into(),
        port: None,
        user: Some("dev".into()),
        folder: String::new(),
    }
}

fn kept(host: &str) -> Kept {
    Kept {
        target: target(host),
        server: None,
    }
}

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

/// A served hub with nothing kept on disk, and a client of it.
fn served(name: &str) -> (ide_core::testing::Scratch, Arc<Client>) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    ide_server::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
    (dir, Arc::new(client))
}

#[test]
fn added_servers_are_listed_by_account_in_the_order_they_came() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    servers.attach(Kept {
        target: Target {
            port: Some(2222),
            ..target("two")
        },
        server: None,
    });
    let sections = servers.sections();
    let keys: Vec<&str> = sections.iter().map(|(key, _, _)| key.as_str()).collect();
    assert_eq!(keys, ["dev@one", "dev@two:2222"]);
    assert!(
        sections
            .iter()
            .all(|(_, reach, list)| *reach == Reach::Connecting && list.is_empty())
    );
    assert_eq!(servers.target("dev@one"), Some(target("one")));
    assert!(servers.target("dev@three").is_none());
    assert!(servers.client("dev@one").is_none(), "not reached yet");
}

#[test]
fn the_app_keeps_each_server_by_its_machine() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    servers.attach(kept("two"));
    let listed = servers.kept();
    assert_eq!(listed, vec![kept("one"), kept("two")]);
    let json = serde_json::to_string(&listed).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Kept>>(&json).unwrap(), listed);
    servers.remove("dev@one");
    assert_eq!(servers.kept(), vec![kept("two")]);
    servers.remove("dev@nowhere");
    assert_eq!(servers.sections().len(), 1);
}

#[test]
fn a_workspace_is_found_on_its_server_and_left_out_once_forgotten() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    servers.update("dev@one", |server| {
        server.list = WorkspaceList {
            revision: 2,
            workspaces: vec![entry("a"), entry("b")],
        };
    });
    assert_eq!(servers.entry("dev@one", "b"), Some(entry("b")));
    assert!(servers.entry("dev@one", "c").is_none());
    assert!(servers.entry("dev@two", "a").is_none());
    servers.forget("dev@one", "a");
    assert_eq!(servers.sections()[0].2, vec![entry("b")]);
    servers.forget("dev@two", "b");
    assert_eq!(
        servers.sections()[0].2.len(),
        1,
        "another server's forgetting leaves it"
    );
}

#[test]
fn a_failed_server_is_tried_again_and_a_connected_one_is_not() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    assert!(!servers.reached("dev@one", Err(Explained("refused".into()).into())));
    assert_eq!(servers.sections()[0].1, Reach::Failed("refused".into()));
    assert_eq!(servers.again("dev@one"), Some(target("one")));
    assert_eq!(servers.sections()[0].1, Reach::Connecting);
    assert!(servers.again("dev@two").is_none(), "no longer added");
    let (_dir, client) = served("srv-reached");
    assert!(servers.reached("dev@one", Ok(Arc::clone(&client))));
    assert_eq!(servers.sections()[0].1, Reach::Connected);
    assert!(
        servers
            .client("dev@one")
            .is_some_and(|known| Arc::ptr_eq(&known, &client))
    );
    assert!(servers.again("dev@one").is_none(), "connected");
    assert!(!servers.reached("dev@one", Err(Explained("ended".into()).into())));
    assert!(servers.client("dev@one").is_none(), "an ended connection is let go");
}

#[test]
fn a_server_one_side_is_too_old_for_says_so_and_is_still_tried_again() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    servers.reached("dev@one", Err(Explained("refused".into()).into()));
    assert_eq!(servers.mismatch("dev@one"), None, "it may answer later");
    let mismatch = Mismatch {
        brief: "old",
        why: "update it".into(),
    };
    servers.reached("dev@one", Err(Lost::Mismatch(mismatch.clone())));
    assert_eq!(servers.sections()[0].1, Reach::Mismatch(mismatch));
    assert_eq!(servers.mismatch("dev@one").as_deref(), Some("update it"));
    assert_eq!(servers.again("dev@one"), Some(target("one")));
}

#[test]
fn a_server_is_found_by_the_id_others_know_it_by_also_after_the_app_started_anew() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    assert_eq!(servers.known_as("ab"), None);
    assert!(servers.know("dev@one", "ab") && !servers.know("dev@one", "ab"));
    assert!(!servers.know("dev@two", "ab"), "it is not added");
    let next = Servers::default();
    servers.kept().into_iter().for_each(|kept| next.attach(kept));
    assert_eq!(next.known_as("ab").as_deref(), Some("dev@one"));
    let before = serde_json::json!({ "target": target("one") });
    assert_eq!(
        serde_json::from_value::<Kept>(before).unwrap(),
        kept("one"),
        "as an earlier app kept it"
    );
}

#[test]
fn the_end_of_a_connection_that_gave_way_to_another_is_told_from_that_of_the_last() {
    let servers = Servers::default();
    servers.attach(kept("one"));
    let ((_a, first), (_b, second)) = (served("srv-first"), served("srv-second"));
    let own = Arc::downgrade(&first);
    servers.reached("dev@one", Ok(first));
    assert!(!servers.is_replaced("dev@one", &own));
    servers.reached("dev@one", Ok(second));
    assert!(servers.is_replaced("dev@one", &own));
    servers.reached("dev@one", Err(Explained("ended".into()).into()));
    assert!(!servers.is_replaced("dev@one", &own), "nothing is connected");
}
