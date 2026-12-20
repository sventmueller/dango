//! What the iPhone does with a server's list of workspaces (docs/phase-25.md, E388): what a server says it can, the
//! id that names the server itself, and the folders to pick a new workspace from.

use serde::{Deserialize, Serialize};

use crate::{Snapshot, mac_prefix};

/// The server makes workspaces, as [`crate::Action::CreateWorkspace`] asks.
pub const CAN_CREATE: &str = "workspaces.create";
/// The server takes workspaces off its list, as [`crate::Action::RemoveWorkspace`] asks.
pub const CAN_REMOVE: &str = "workspaces.remove";
/// The server trusts a workspace's folder, as [`crate::Action::TrustWorkspace`] asks.
pub const CAN_TRUST: &str = "workspaces.trust";
/// The server lists its folders, as [`crate::Want::Folders`] asks.
pub const CAN_BROWSE: &str = "folders.browse";
/// The first message of a new thread may bring images; an older server would drop them without a word.
pub const CAN_OPEN_WITH_IMAGES: &str = "threads.images";
/// Everything a server of this version can about its workspaces.
pub const SERVER_CAN: [&str; 5] = [CAN_CREATE, CAN_REMOVE, CAN_TRUST, CAN_BROWSE, CAN_OPEN_WITH_IMAGES];

/// What the id that names the server itself ends in.
const SERVER_SUFFIX: &str = "server";

/// The id that names the server whose ids start with `prefix`, the target of what is about none of its workspaces.
pub fn server_target(prefix: &str) -> String {
    format!("{prefix}-{SERVER_SUFFIX}")
}

/// Whether `id` names a server itself rather than one of its workspaces or sessions.
pub fn is_server_target(id: &str) -> bool {
    id.split_once('-').is_some_and(|(_, rest)| rest == SERVER_SUFFIX)
}

/// The folders inside one folder of a server, for picking a new workspace's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderList {
    /// The folder's path on the server, which the next [`crate::Want::Folders`] and a new workspace name.
    pub folder: String,
    /// The path as the server shows it, with `~` for the home folder.
    pub shown: String,
    /// The folder above, `None` at the home folder, above which nothing is shown.
    pub parent: Option<String>,
    /// The names of the folders in it, without hidden ones.
    pub folders: Vec<String>,
}

/// A server as a section of the app shows it: the prefix of its ids and what it can.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    /// `None` for an older snapshot without workspaces, whose prefix nothing tells.
    pub prefix: Option<String>,
    pub can: Vec<String>,
}

impl Host {
    pub(crate) fn of(snapshot: &Snapshot) -> Host {
        Host {
            prefix: snapshot.prefix(),
            can: snapshot.can.clone(),
        }
    }

    /// Whether the server can `what`, one of [`SERVER_CAN`]; an older server says nothing and can none.
    pub fn can(&self, what: &str) -> bool {
        self.prefix.is_some() && self.can.iter().any(|can| can == what)
    }

    /// The id that names the server itself.
    pub fn target(&self) -> Option<String> {
        self.prefix.as_deref().map(server_target)
    }
}

impl Snapshot {
    /// The prefix of the ids of whoever wrote it: as it says, else as its first workspace or session shows.
    pub fn prefix(&self) -> Option<String> {
        if !self.prefix.is_empty() {
            return Some(self.prefix.clone());
        }
        (self.workspaces.first().map(|w| w.id.as_str()))
            .or_else(|| self.sessions.first().map(|s| s.id.as_str()))
            .map(|id| mac_prefix(id).to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Command, Demo, Source, Want, from_json, to_json};

    #[test]
    fn an_empty_server_has_its_prefix_and_a_target_of_its_own() {
        let empty = Snapshot {
            prefix: "srv1".into(),
            can: SERVER_CAN.map(str::to_owned).to_vec(),
            ..Snapshot::default()
        };
        let host = Host::of(&empty);
        assert_eq!(host.prefix.as_deref(), Some("srv1"));
        assert_eq!(host.target().as_deref(), Some("srv1-server"));
        assert!(host.can(CAN_CREATE));
        assert!(is_server_target("srv1-server"));
        assert!(!is_server_target("srv1-w0123"));
        let read = Snapshot::from_json(&empty.to_json()).expect("readable");
        assert_eq!(read.prefix().as_deref(), Some("srv1"));

        let older = Snapshot {
            workspaces: Demo.workspaces(),
            ..Snapshot::default()
        };
        let host = Host::of(&older);
        assert_eq!(host.prefix.as_deref(), Some(mac_prefix(&Demo.workspaces()[0].id)));
        assert!(!host.can(CAN_CREATE), "an older server offers nothing");
        assert!(
            !older.to_json().contains("\"can\""),
            "nothing written an older app trips over"
        );
        assert_eq!(Host::of(&Snapshot::default()), Host::default());
    }

    #[test]
    fn the_workspace_actions_survive_their_record() {
        let actions = [
            Action::CreateWorkspace {
                server: server_target("srv1"),
                folder: "/home/me/code/app".into(),
                name: Some("App".into()),
                make_folder: true,
                trust: true,
            },
            Action::RemoveWorkspace {
                workspace: "srv1-w0123".into(),
                stop: false,
            },
            Action::TrustWorkspace {
                workspace: "srv1-w0123".into(),
                trusted: true,
            },
            Action::Fetch(Want::Folders {
                server: server_target("srv1"),
                folder: None,
            }),
        ];
        for action in actions {
            let command = Command {
                id: "c1".into(),
                sent: 1.0,
                action,
            };
            assert_eq!(from_json::<Command>(&to_json(&command)).as_ref(), Some(&command));
            assert!(command.is_for("srv1"));
            assert!(!command.is_for("srv2"));
        }
        let lean: Command = from_json(
            r#"{"id":"c2","sent":1.0,"action":{"CreateWorkspace":{"server":"srv1-server","folder":"code"}}}"#,
        )
        .expect("the optional fields have defaults");
        assert_eq!(
            lean.action,
            Action::CreateWorkspace {
                server: "srv1-server".into(),
                folder: "code".into(),
                name: None,
                make_folder: false,
                trust: false,
            }
        );
        let remove: Command =
            from_json(r#"{"id":"c3","sent":1.0,"action":{"RemoveWorkspace":{"workspace":"srv1-w1"}}}"#)
                .expect("stop defaults to no");
        assert_eq!(
            remove.action,
            Action::RemoveWorkspace {
                workspace: "srv1-w1".into(),
                stop: false
            }
        );
    }

    #[test]
    fn folders_and_running_work_survive_their_detail() {
        use crate::Detail;
        for detail in [
            Detail::Folders(FolderList {
                folder: "/home/me".into(),
                shown: "~".into(),
                parent: None,
                folders: vec!["code".into(), "Documents".into()],
            }),
            Detail::Busy(vec!["zsh".into(), "Fix the build".into()]),
        ] {
            assert_eq!(from_json::<Detail>(&to_json(&detail)), Some(detail));
        }
    }

    #[test]
    fn the_demo_shows_a_server_without_workspaces_and_folders_to_pick() {
        use crate::Detail;
        let snapshots = Demo.snapshots();
        let groups = snapshots.groups();
        let hosts = snapshots.hosts();
        assert_eq!(groups.len(), hosts.len());
        assert_eq!(
            snapshots.workspaces(),
            Demo.workspaces(),
            "the same workspaces as before"
        );
        let (name, empty) = groups.last().expect("a section");
        assert_eq!(name, "build-2");
        assert!(empty.is_empty());
        assert!(hosts.iter().all(|host| host.can(CAN_CREATE)));
        let Some(Detail::Folders(home)) = Demo.detail(&Want::Folders {
            server: server_target("demo3"),
            folder: None,
        }) else {
            panic!("no folders");
        };
        assert_eq!(home.shown, "~");
        assert_eq!(home.parent, None);
        let Some(Detail::Folders(repos)) = Demo.detail(&Want::Folders {
            server: server_target("demo3"),
            folder: Some(format!("{}/Repos", home.folder)),
        }) else {
            panic!("no folders");
        };
        assert_eq!(repos.shown, "~/Repos");
        assert_eq!(repos.parent.as_deref(), Some(home.folder.as_str()));
        assert_eq!(repos.folders, ["app", "site", "tools"]);
    }
}
