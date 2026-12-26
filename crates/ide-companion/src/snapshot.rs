//! What a Mac publishes in the shared CloudKit container, and the app's view of every Mac's publication.

use serde::{Deserialize, Serialize};

use crate::{Accounts, Session, Source, Workspace, lenient, mac_prefix};

/// The server makes workspaces, as [`crate::Action::CreateWorkspace`] asks.
pub const CAN_CREATE: &str = "workspaces.create";

/// The record type of a Mac's publication; one record per running instance.
pub const RECORD_TYPE: &str = "Mac";
/// The field holding the [`Snapshot`] as JSON.
pub const FIELD: &str = "snapshot";

/// The workspaces open on one Mac and their sessions at one moment; workspace ids are unique across Macs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The computer's name, also available when it has no workspaces open.
    #[serde(default)]
    pub mac: String,
    /// The app that wrote it, so that two apps on one Mac are told apart; empty in older snapshots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    /// The workspaces in the order the Mac's sidebar lists them.
    #[serde(deserialize_with = "lenient::entries")]
    pub workspaces: Vec<Workspace>,
    #[serde(deserialize_with = "lenient::entries")]
    pub sessions: Vec<Session>,
    /// The Mac reads commands from their encrypted twins and writes its threads and answers there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sealed: bool,
    /// The Mac takes `Watch` and writes agent threads only for the sessions an iPhone watches.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watch: bool,
    /// The server takes [`crate::Action::TypeKeys`] and [`crate::Action::TypeText`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub types: bool,
    /// What kind of machine wrote it; older snapshots are all from Macs.
    #[serde(
        default,
        skip_serializing_if = "Device::is_mac",
        deserialize_with = "lenient::or_default"
    )]
    pub device: Device,
    /// The agent accounts the iPhone switches, while the user turned them on on this Mac.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient::or_default"
    )]
    pub accounts: Option<Accounts>,
    /// The prefix of its ids, which names a server without workspaces too; empty in older snapshots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    /// What the server does with its list of workspaces, of [`crate::SERVER_CAN`]; an older one says nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub can: Vec<String>,
}

/// What kind of machine publishes a snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    /// A Mac with Dango.
    #[default]
    #[serde(alias = "Mac")]
    Mac,
    /// A Linux server with `ide-server`, which the iPhone reads directly.
    #[serde(alias = "Linux")]
    Linux,
}

impl Device {
    fn is_mac(&self) -> bool {
        *self == Device::Mac
    }
}

impl Snapshot {
    /// The snapshot as the record's field holds it.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The snapshot a record's field holds, `None` for one this version cannot read.
    pub fn from_json(text: &str) -> Option<Snapshot> {
        serde_json::from_str(text).ok()
    }
}

/// A stored snapshot with the CloudKit server's modification time.
pub struct Publication {
    /// The instance's record name, used to order instances with the same computer name.
    pub record: String,
    /// When it last reported to CloudKit, in seconds since 1970.
    pub modified: f64,
    /// The published workspaces and sessions.
    pub snapshot: Snapshot,
}

impl Publication {
    /// Puts `found`, read by its name `record`, into `publications`, where it replaces that record's older one; `None`,
    /// as for a record that is gone, takes it out.
    pub fn take_in(publications: &mut Vec<Publication>, record: &str, found: Option<Publication>) {
        let at = publications.iter().position(|kept| kept.record == record);
        match (at, found) {
            (Some(at), Some(found)) if found.modified >= publications[at].modified => publications[at] = found,
            (Some(_), Some(_)) => {}
            (Some(at), None) => {
                publications.remove(at);
            }
            (None, Some(found)) => publications.push(found),
            (None, None) => {}
        }
    }

    /// The publications a query `found`, each replaced by the one of `kept` of its record when that is newer, as one
    /// read by name since: the query's index may lag behind the record.
    pub fn newest(kept: Vec<Publication>, found: Vec<Publication>) -> Vec<Publication> {
        let mut kept = kept;
        found
            .into_iter()
            .map(|found| match kept.iter().position(|old| old.record == found.record) {
                Some(at) if kept[at].modified > found.modified => kept.swap_remove(at),
                _ => found,
            })
            .collect()
    }

    /// Whether this instance has reported to CloudKit in the last three minutes.
    pub fn is_fresh(&self, now: f64) -> bool {
        Publication::fresh_at(self.modified, now)
    }

    /// Whether an instance that reported last at `modified` has done so in the last three minutes.
    pub fn fresh_at(modified: f64, now: f64) -> bool {
        now - modified < 180.0
    }

    /// Whether the app lists this instance, which it does while it is fresh.
    pub fn is_active(&self, now: f64) -> bool {
        self.is_fresh(now)
    }

    /// The computer's name, followed by the app's when another app than `own` wrote the snapshot.
    fn label(&self, own: &str) -> String {
        let app = &self.snapshot.app;
        if app.is_empty() || app == own {
            self.mac().to_owned()
        } else {
            format!("{} · {app}", self.mac())
        }
    }

    fn mac(&self) -> &str {
        if !self.snapshot.mac.is_empty() {
            return &self.snapshot.mac;
        }
        // Older snapshots only included the computer name on each workspace.
        self.snapshot
            .workspaces
            .first()
            .map(|w| w.mac.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Mac")
    }
}

/// What the active Macs can, as their snapshots announce it: read commands from encrypted twins and write threads only
/// for the sessions an iPhone watches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Abilities {
    /// The prefixes of the Macs that read encrypted twins.
    sealing: Vec<String>,
    /// The prefixes of those that take single keys and texts for a terminal.
    typing: Vec<String>,
    /// Every active Mac reads encrypted twins, and there is one.
    all_seal: bool,
    /// Every active Mac takes `Watch`, and there is one.
    all_watch: bool,
    /// The prefixes of the Macs whose app leaves out threads nobody watches; a server writes them all.
    withholding: Vec<String>,
}

impl Abilities {
    pub fn of(snapshots: &Snapshots) -> Abilities {
        let prefix = Snapshot::prefix;
        let all = |has: fn(&Snapshot) -> bool| !snapshots.0.is_empty() && snapshots.0.iter().all(has);
        Abilities {
            sealing: (snapshots.0.iter())
                .filter(|snapshot| snapshot.sealed)
                .filter_map(prefix)
                .collect(),
            typing: (snapshots.0.iter())
                .filter(|snapshot| snapshot.types)
                .filter_map(prefix)
                .collect(),
            all_seal: all(|snapshot| snapshot.sealed),
            all_watch: all(|snapshot| snapshot.watch),
            withholding: (snapshots.0.iter())
                .filter(|snapshot| snapshot.watch && !snapshot.can.iter().any(|can| can == CAN_CREATE))
                .filter_map(prefix)
                .collect(),
        }
    }

    /// Whether the Mac that workspace or session id `id` belongs to reads encrypted commands.
    pub fn seals(&self, id: &str) -> bool {
        self.sealing.iter().any(|prefix| prefix == mac_prefix(id))
    }

    /// Whether the Mac that session id `id` belongs to takes [`crate::Action::TypeKeys`] and [`crate::Action::TypeText`].
    pub fn types(&self, id: &str) -> bool {
        self.typing.iter().any(|prefix| prefix == mac_prefix(id))
    }

    /// Whether every active Mac reads them, as a record all of them read needs.
    pub fn seal_all(&self) -> bool {
        self.all_seal
    }

    /// Whether every active Mac takes `Watch`, so that the presence record, which all of them read, may carry it.
    pub fn watch(&self) -> bool {
        self.all_watch
    }

    /// Whether the thread of session `id` may be out of date in iCloud while no iPhone watches it.
    pub fn withholds(&self, id: &str) -> bool {
        self.all_watch && self.withholding.iter().any(|prefix| prefix == mac_prefix(id))
    }
}

/// The active snapshots, read as one source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshots(pub(crate) Vec<Snapshot>);

impl Snapshots {
    /// Builds the visible list, with one section per instance and numbered names where names coincide; an instance of
    /// another app than `own` carries that app's name beside the computer's.
    pub fn active(records: &[Publication], now: f64, own: &str) -> Self {
        let mut active: Vec<_> = records
            .iter()
            .filter(|record| record.is_active(now))
            .map(|record| (record.label(own), record))
            .collect();
        active.sort_by(|(a, x), (b, y)| (a, &x.record).cmp(&(b, &y.record)));
        let mut snapshots = Vec::with_capacity(active.len());
        for group in active.chunk_by(|(a, _), (b, _)| a == b) {
            for (index, (name, record)) in group.iter().enumerate() {
                let mut snapshot = record.snapshot.clone();
                snapshot.mac = if group.len() == 1 {
                    name.to_owned()
                } else {
                    format!("{name} ({})", index + 1)
                };
                for workspace in &mut snapshot.workspaces {
                    workspace.mac.clone_from(&snapshot.mac);
                }
                snapshots.push(snapshot);
            }
        }
        leave_out_served(&mut snapshots);
        Self(snapshots)
    }

    /// The snapshots `snapshots` as they are, as for the demo.
    pub(crate) fn of(snapshots: Vec<Snapshot>) -> Self {
        Self(snapshots)
    }

    /// The named sections shown in the companion, each with its instance's workspaces.
    pub fn groups(&self) -> Vec<(String, Vec<Workspace>)> {
        self.0.iter().map(|s| (s.mac.clone(), s.workspaces.clone())).collect()
    }

    /// The kind of machine of each section of [`Snapshots::groups`], in the same order.
    pub fn devices(&self) -> Vec<Device> {
        self.0.iter().map(|s| s.device).collect()
    }

    /// The agent accounts of each instance that offers them, with the name its section has.
    pub fn accounts(&self) -> Vec<(String, Accounts)> {
        (self.0.iter())
            .filter_map(|s| Some((s.mac.clone(), s.accounts.clone()?)))
            .filter(|(_, accounts)| !accounts.agents.is_empty())
            .collect()
    }
}

/// Drops a Mac's entry of a remote workspace, and its sessions, where its own server's fresh entry is shown too.
fn leave_out_served(snapshots: &mut [Snapshot]) {
    let shown: std::collections::HashSet<String> = (snapshots.iter())
        .flat_map(|snapshot| snapshot.workspaces.iter().map(|workspace| workspace.id.clone()))
        .collect();
    for snapshot in snapshots {
        let gone: Vec<String> = (snapshot.workspaces.iter())
            .filter(|workspace| workspace.served.as_ref().is_some_and(|id| shown.contains(id)))
            .map(|workspace| workspace.id.clone())
            .collect();
        snapshot.workspaces.retain(|workspace| !gone.contains(&workspace.id));
        snapshot.sessions.retain(|session| !gone.contains(&session.workspace));
    }
}

impl Source for Snapshots {
    fn workspaces(&self) -> Vec<Workspace> {
        self.0.iter().flat_map(|s| s.workspaces.iter().cloned()).collect()
    }

    /// Only those the workspace's own machine lists: another one's would stand in it and take what is meant for it.
    fn sessions(&self, workspace: &str) -> Vec<Session> {
        self.0
            .iter()
            .filter(|s| s.workspaces.iter().any(|own| own.id == workspace))
            .flat_map(|s| s.sessions.iter())
            .filter(|s| s.workspace == workspace)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Demo;

    #[test]
    fn a_snapshot_survives_its_record_and_feeds_the_app() {
        let workspaces = Demo.workspaces();
        let sessions = workspaces.iter().flat_map(|w| Demo.sessions(&w.id)).collect();
        let snapshot = Snapshot {
            workspaces,
            sessions,
            ..Snapshot::default()
        };
        let read = Snapshot::from_json(&snapshot.to_json());
        assert_eq!(read.as_ref(), Some(&snapshot));
        let all = Snapshots(vec![snapshot]);
        assert_eq!(all.workspaces(), Demo.workspaces());
        assert_eq!(all.sessions("app"), Demo.sessions("app"));
        assert!(Snapshot::from_json("{").is_none());
    }

    #[test]
    fn commands_are_sealed_for_the_macs_that_read_twins() {
        let on = |prefix: &str, sealed| Snapshot {
            workspaces: vec![Workspace {
                id: format!("{prefix}-1.2"),
                ..Demo.workspaces().remove(0)
            }],
            sealed,
            ..Snapshot::default()
        };
        let abilities = Abilities::of(&Snapshots(vec![on("mac1", true), on("mac2", false)]));
        assert!(abilities.seals("mac1-1.2-7"));
        assert!(!abilities.seals("mac2-1.2-7"));
        assert!(!abilities.seal_all());
        assert!(Abilities::of(&Snapshots(vec![on("mac1", true)])).seal_all());
        assert!(!Abilities::default().seal_all());
        assert!(!abilities.watch());
        assert!(!abilities.types("mac1-1.2-7"));
        let typing = Snapshot {
            types: true,
            ..on("mac1", false)
        };
        let abilities = Abilities::of(&Snapshots(vec![typing, on("mac2", false)]));
        assert!(abilities.types("mac1-1.2-7") && !abilities.types("mac2-1.2-7"));
        let watching = Snapshot {
            watch: true,
            ..on("mac1", true)
        };
        let server = Snapshot {
            watch: true,
            can: crate::SERVER_CAN.map(str::to_owned).to_vec(),
            ..on("mac2", true)
        };
        let abilities = Abilities::of(&Snapshots(vec![watching.clone(), server]));
        assert!(abilities.watch() && abilities.withholds("mac1-1.2-7"));
        assert!(!abilities.withholds("mac2-1.2-7"), "a server writes every thread");
        let abilities = Abilities::of(&Snapshots(vec![watching, on("mac2", true)]));
        assert!(
            !abilities.watch() && !abilities.withholds("mac1-1.2-7"),
            "without a watch from the iPhone its Macs write every thread"
        );
        assert!(
            !Snapshot::default().to_json().contains("sealed"),
            "older Macs write no flag"
        );
    }

    fn dated(record: &str, modified: f64, mac: &str) -> Publication {
        Publication {
            record: record.to_owned(),
            modified,
            snapshot: Snapshot {
                mac: mac.to_owned(),
                ..Snapshot::default()
            },
        }
    }

    fn names(publications: &[Publication]) -> Vec<(&str, f64, &str)> {
        publications
            .iter()
            .map(|p| (p.record.as_str(), p.modified, p.snapshot.mac.as_str()))
            .collect()
    }

    #[test]
    fn a_record_read_by_name_replaces_only_an_older_copy() {
        let mut kept = vec![dated("mac-a", 10.0, "A"), dated("mac-b", 10.0, "B")];
        Publication::take_in(&mut kept, "mac-a", Some(dated("mac-a", 12.0, "A2")));
        Publication::take_in(&mut kept, "mac-b", Some(dated("mac-b", 9.0, "B0")));
        Publication::take_in(&mut kept, "mac-c", Some(dated("mac-c", 1.0, "C")));
        assert_eq!(
            names(&kept),
            [("mac-a", 12.0, "A2"), ("mac-b", 10.0, "B"), ("mac-c", 1.0, "C")]
        );
        Publication::take_in(&mut kept, "mac-b", None);
        Publication::take_in(&mut kept, "mac-x", None);
        assert_eq!(names(&kept), [("mac-a", 12.0, "A2"), ("mac-c", 1.0, "C")]);
    }

    #[test]
    fn a_lagging_query_keeps_what_was_read_by_name_since() {
        let kept = vec![dated("mac-a", 12.0, "new"), dated("mac-b", 5.0, "old")];
        let found = vec![
            dated("mac-a", 10.0, "lagging"),
            dated("mac-b", 6.0, "newer"),
            dated("mac-c", 1.0, "C"),
        ];
        assert_eq!(
            names(&Publication::newest(kept, found)),
            [("mac-a", 12.0, "new"), ("mac-b", 6.0, "newer"), ("mac-c", 1.0, "C")]
        );
    }

    #[test]
    fn same_name_instances_have_separate_sections_until_their_own_snapshot_expires() {
        let publication = |record: &str, name: &str, modified| Publication {
            record: record.to_owned(),
            modified,
            snapshot: Snapshot {
                mac: name.to_owned(),
                workspaces: Demo
                    .workspaces()
                    .into_iter()
                    .take(1)
                    .map(|mut workspace| {
                        workspace.id = format!("{record}-1");
                        workspace
                    })
                    .collect(),
                ..Snapshot::default()
            },
        };
        let records = [
            publication("debug", "Mac", 100.0),
            publication("studio", "Studio", 245.0),
            publication("app", "Mac", 250.0),
        ];
        let visible = Snapshots::active(&records, 279.0, "");
        let workspaces = visible.workspaces();
        assert_eq!(
            workspaces
                .iter()
                .map(|w| (w.id.as_str(), w.mac.as_str()))
                .collect::<Vec<_>>(),
            [("app-1", "Mac (1)"), ("debug-1", "Mac (2)"), ("studio-1", "Studio")]
        );

        let groups = Snapshots::active(&records, 280.0, "").groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "Mac");
        assert_eq!(groups[0].1[0].id, "app-1");
    }

    #[test]
    fn an_active_instance_can_have_an_empty_section_and_older_records_still_have_a_name() {
        let records = [
            Publication {
                record: "empty".into(),
                modified: 90.0,
                snapshot: Snapshot {
                    mac: "Empty".into(),
                    ..Snapshot::default()
                },
            },
            Publication {
                record: "legacy".into(),
                modified: 90.0,
                snapshot: Snapshot::from_json(
                    r#"{"workspaces":[{"id":"a-1","name":"App","path":"~/app","mac":"Old"}],"sessions":[]}"#,
                )
                .expect("older snapshots still decode"),
            },
        ];
        let groups = Snapshots::active(&records, 100.0, "").groups();
        assert_eq!(groups[0], ("Empty".into(), Vec::new()));
        assert_eq!(groups[1].0, "Old");
    }

    #[test]
    fn another_apps_instance_on_the_same_mac_carries_its_name() {
        let publication = |record: &str, app: &str| Publication {
            record: record.to_owned(),
            modified: 90.0,
            snapshot: Snapshot {
                mac: "Mac".into(),
                app: app.into(),
                ..Snapshot::default()
            },
        };
        let records = [
            publication("own", "Own"),
            publication("other", "Other"),
            publication("old", ""),
        ];
        let names: Vec<String> = Snapshots::active(&records, 100.0, "Own")
            .groups()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Mac (1)", "Mac (2)", "Mac · Other"]);
    }

    #[test]
    fn a_linux_server_is_listed_while_it_is_fresh_like_a_mac() {
        let publication = |record: &str, device, modified| Publication {
            record: record.to_owned(),
            modified,
            snapshot: Snapshot {
                mac: record.to_owned(),
                device,
                workspaces: Demo.workspaces().into_iter().take(1).collect(),
                ..Snapshot::default()
            },
        };
        let records = [
            publication("mac", Device::Mac, 0.0),
            publication("quiet", Device::Linux, 0.0),
            publication("live", Device::Linux, 990.0),
        ];
        let shown = Snapshots::active(&records, 1_000.0, "");
        let groups = shown.groups();
        assert_eq!(
            groups.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            ["live"]
        );
        assert_eq!(shown.devices(), [Device::Linux]);
        let json = Snapshot {
            device: Device::Linux,
            ..Snapshot::default()
        }
        .to_json();
        assert!(json.contains("\"linux\"") && !Snapshot::default().to_json().contains("device"));
    }

    #[test]
    fn a_session_another_server_lists_for_a_workspace_is_left_out() {
        let workspace = |id: &str| Workspace {
            id: id.into(),
            ..Demo.workspaces().remove(0)
        };
        let session = |id: &str, workspace: &str| Session {
            id: id.into(),
            workspace: workspace.into(),
            ..Demo.sessions("app").remove(0)
        };
        let shown = Snapshots(vec![
            Snapshot {
                workspaces: vec![workspace("a.0-w1")],
                sessions: vec![session("a.0-a1", "a.0-w1")],
                ..Snapshot::default()
            },
            Snapshot {
                workspaces: vec![workspace("b.0-w1")],
                sessions: vec![session("b.0-a1", "a.0-w1"), session("b.0-a2", "b.0-w1")],
                ..Snapshot::default()
            },
        ]);
        let ids = |workspace| shown.sessions(workspace).into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids("a.0-w1"), ["a.0-a1"]);
        assert_eq!(ids("b.0-w1"), ["b.0-a2"]);
    }

    #[test]
    fn a_remote_workspace_its_server_shows_itself_is_listed_once() {
        let linux_id = "srv.0-w1".to_owned();
        let from = |record: &str, device, workspace: Workspace, modified| Publication {
            record: record.to_owned(),
            modified,
            snapshot: Snapshot {
                mac: record.to_owned(),
                device,
                sessions: Demo
                    .sessions("app")
                    .into_iter()
                    .map(|session| Session {
                        workspace: workspace.id.clone(),
                        ..session
                    })
                    .collect(),
                workspaces: vec![workspace],
                ..Snapshot::default()
            },
        };
        let base = Demo.workspaces().remove(0);
        let on_mac = Workspace {
            id: "mac.0-w9".into(),
            served: Some(linux_id.clone()),
            ..base.clone()
        };
        let on_linux = Workspace { id: linux_id, ..base };
        let mac = || from("mac", Device::Mac, on_mac.clone(), 990.0);
        let now = 1_000.0;
        let ids = |shown: &Snapshots| shown.workspaces().into_iter().map(|w| w.id).collect::<Vec<_>>();
        let both = [mac(), from("linux", Device::Linux, on_linux.clone(), 995.0)];
        let shown = Snapshots::active(&both, now, "");
        assert_eq!(ids(&shown), ["srv.0-w1"]);
        assert!(shown.sessions("mac.0-w9").is_empty(), "the Mac's sessions of it go too");
        let quiet = [mac(), from("linux", Device::Linux, on_linux, 0.0)];
        assert_eq!(
            ids(&Snapshots::active(&quiet, now, "")),
            ["mac.0-w9"],
            "a quiet server's entry does not count"
        );
        assert_eq!(ids(&Snapshots::active(&[mac()], now, "")), ["mac.0-w9"]);
    }
}
