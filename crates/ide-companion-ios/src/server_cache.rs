//! What the iPhone keeps of the servers it reads directly (E306): their last snapshots, shown at launch until the first
//! direct read settles them, and the id each server shows a Mac's remote workspace by, so that workspace is listed once
//! even while its Mac does not say the id.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ide_companion::{Device, Publication, Snapshot};
use ide_wire_net::Fingerprint;
use serde::{Deserialize, Serialize};

/// How long a server's snapshot is kept after it last answered.
const KEEP: f64 = 30.0 * 24.0 * 3600.0;

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Kept {
    #[serde(default)]
    snapshots: Vec<KeptSnapshot>,
    #[serde(default)]
    served: Vec<Served>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeptSnapshot {
    record: String,
    modified: f64,
    snapshot: Snapshot,
    /// The certificate of the server that answered with it, in hexadecimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<String>,
}

/// A remote workspace as a Mac lists it, by its server and path there, and the id its server shows it by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Served {
    remote: String,
    path: String,
    id: String,
}

/// A kept snapshot shown at launch, with when its server last answered.
pub(crate) struct Provisional {
    pub(crate) publication: Publication,
    pub(crate) answered: f64,
}

impl Kept {
    /// What `path` holds; nothing when it is missing or unreadable, as the servers' next answers fill it again.
    pub(crate) fn read(path: &Path) -> Kept {
        match std::fs::read(path).map(|bytes| serde_json::from_slice(&bytes)) {
            Ok(Ok(kept)) => kept,
            Ok(Err(why)) => {
                crate::diag::failed("reading the kept servers", &why);
                Kept::default()
            }
            Err(why) => {
                if why.kind() != std::io::ErrorKind::NotFound {
                    crate::diag::failed("opening the kept servers", &why);
                }
                Kept::default()
            }
        }
    }

    pub(crate) fn write(&self, path: &Path) {
        let written = serde_json::to_vec(self)
            .map_err(std::io::Error::other)
            .and_then(|bytes| ide_companion::outbox::write_atomic(path, &bytes));
        if let Err(why) = written {
            crate::diag::failed("keeping the servers", &why);
        }
    }

    /// The kept snapshots, each as if read `now` so they show until the first direct read settles them.
    pub(crate) fn provisional(&self, now: f64) -> Vec<Provisional> {
        (self.snapshots.iter())
            .filter(|kept| now - kept.modified < KEEP)
            .map(|kept| Provisional {
                publication: Publication {
                    record: kept.record.clone(),
                    modified: now,
                    snapshot: kept.snapshot.clone(),
                },
                answered: kept.modified,
            })
            .collect()
    }

    /// The Linux servers of the kept snapshots, each by the prefix of its ids and its certificate.
    pub(crate) fn linux_servers(&self) -> Vec<(String, Fingerprint)> {
        (self.snapshots.iter())
            .filter(|kept| kept.snapshot.device == Device::Linux)
            .filter_map(|kept| Some((kept.snapshot.prefix()?, Fingerprint::from_hex(kept.server.as_deref()?)?)))
            .collect()
    }

    /// Whether the snapshot of a Linux server in `publication`, read from `server`, is not noted as that server's yet.
    pub(crate) fn is_new_linux(&self, publication: &Publication, server: Fingerprint) -> bool {
        publication.snapshot.device == Device::Linux
            && !(self.snapshots.iter())
                .any(|kept| kept.record == publication.record && kept.server.as_deref() == Some(&server.to_hex()))
    }

    /// Takes in what a direct read `found`, the snapshot and the certificate of its server, replacing its record's older
    /// one; says whether anything changed.
    pub(crate) fn take_direct(&mut self, found: Option<(&Publication, Fingerprint)>, now: f64) -> bool {
        let before = self.snapshots.len();
        self.snapshots.retain(|kept| now - kept.modified < KEEP);
        let mut changed = self.snapshots.len() != before;
        if let Some((publication, server)) = found {
            let fresh = KeptSnapshot {
                record: publication.record.clone(),
                modified: publication.modified,
                snapshot: publication.snapshot.clone(),
                server: Some(server.to_hex()),
            };
            match self.snapshots.iter_mut().find(|kept| kept.record == fresh.record) {
                Some(kept) => *kept = fresh,
                None => self.snapshots.push(fresh),
            }
            changed = true;
        }
        changed
    }

    /// Notes the ids the Macs of `publications` give their remote workspaces by and gives the ones a Mac leaves out
    /// those noted before; says whether a new id was noted.
    pub(crate) fn settle_served(&mut self, publications: &mut [Publication]) -> bool {
        let mut noted = false;
        let macs = (publications.iter_mut()).filter(|publication| publication.snapshot.device == Device::Mac);
        for workspace in macs.flat_map(|publication| publication.snapshot.workspaces.iter_mut()) {
            let Some(remote) = workspace.remote.clone() else {
                continue;
            };
            let known = (self.served.iter_mut()).find(|known| known.remote == remote && known.path == workspace.path);
            match (&workspace.served, known) {
                (Some(id), Some(known)) if known.id != *id => {
                    known.id.clone_from(id);
                    noted = true;
                }
                (Some(_), Some(_)) => {}
                (Some(id), None) => {
                    self.served.push(Served {
                        remote,
                        path: workspace.path.clone(),
                        id: id.clone(),
                    });
                    noted = true;
                }
                (None, Some(known)) => workspace.served = Some(known.id.clone()),
                (None, None) => {}
            }
        }
        noted
    }
}

/// A record shown from what was kept, by the times it is shown under, before and after the first round of direct reads.
pub(crate) struct Unheard {
    pub(crate) record: String,
    pub(crate) shown: [f64; 2],
}

/// The prefixes of the servers `records` show as they were kept, which say nothing of the tabs there now.
pub(crate) fn unheard(records: &[Publication], kept: &[Unheard]) -> HashSet<String> {
    (records.iter())
        .filter(|known| (kept.iter()).any(|kept| kept.record == known.record && kept.shown.contains(&known.modified)))
        .filter_map(|known| known.snapshot.prefix())
        .collect()
}

/// Where the app keeps it; not among its caches, which iOS empties when it needs room, and with them would go which
/// servers are Linux servers, that iCloud does not lead to.
pub(crate) fn path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(placed(&home))
}

/// The file under `home`, taken over from the caches, where version 1.0.48 kept it.
fn placed(home: &Path) -> PathBuf {
    let path = home.join("Library/Application Support/servers.json");
    let before = home.join("Library/Caches/servers.json");
    if !path.exists() && before.exists() {
        let moved = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&before, &path));
        if let Err(why) = moved {
            crate::diag::failed("taking over the kept servers", &why);
        }
    }
    path
}

/// The publications a query of iCloud `found`, newer ones of `kept` read by name since in their place, and the servers
/// of `kept` read directly, which iCloud never holds.
pub(crate) fn with_query(kept: Vec<Publication>, found: Vec<Publication>) -> Vec<Publication> {
    let (direct, kept): (Vec<_>, Vec<_>) = (kept.into_iter()).partition(|kept| kept.snapshot.device == Device::Linux);
    let mut all = Publication::newest(kept, found);
    for publication in direct {
        if !all.iter().any(|known| known.record == publication.record) {
            all.push(publication);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{Demo, Source, Workspace};

    const BOX: Fingerprint = Fingerprint([7; 32]);

    fn workspace(id: &str, remote: Option<&str>, served: Option<&str>) -> Workspace {
        Workspace {
            id: id.into(),
            path: "/opt/app".into(),
            remote: remote.map(Into::into),
            served: served.map(Into::into),
            ..Demo.workspaces().remove(0)
        }
    }

    fn publication(record: &str, device: Device, workspaces: Vec<Workspace>, modified: f64) -> Publication {
        Publication {
            record: record.into(),
            modified,
            snapshot: Snapshot {
                device,
                workspaces,
                ..Snapshot::default()
            },
        }
    }

    #[test]
    fn a_query_of_icloud_keeps_the_servers_read_directly() {
        let mac = |modified| publication("mac-a", Device::Mac, Vec::new(), modified);
        let server = publication("mac-s", Device::Linux, Vec::new(), 5.0);
        let all = with_query(vec![mac(1.0), server], vec![mac(2.0)]);
        let records: Vec<&str> = all.iter().map(|p| p.record.as_str()).collect();
        assert_eq!(records, ["mac-a", "mac-s"]);
        assert!((all[0].modified - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_mac_that_leaves_out_the_id_gets_the_one_noted_before() {
        let mut kept = Kept::default();
        let mac = |served| publication("mac-a", Device::Mac, vec![workspace("a-1", Some("box"), served)], 1.0);
        let mut said = [mac(Some("s-w1"))];
        assert!(kept.settle_served(&mut said));
        assert!(!kept.settle_served(&mut said), "nothing new the second time");
        let mut silent = [mac(None)];
        assert!(!kept.settle_served(&mut silent));
        assert_eq!(silent[0].snapshot.workspaces[0].served.as_deref(), Some("s-w1"));
        let mut moved = [mac(Some("s-w2"))];
        assert!(kept.settle_served(&mut moved), "a new id replaces the old");
        let mut local = [publication(
            "mac-a",
            Device::Mac,
            vec![workspace("a-2", None, None)],
            1.0,
        )];
        kept.settle_served(&mut local);
        assert_eq!(
            local[0].snapshot.workspaces[0].served, None,
            "a workspace of the Mac itself has none"
        );
    }

    #[test]
    fn kept_snapshots_show_at_launch_until_they_are_a_month_old() {
        let mut kept = Kept::default();
        let server = publication("mac-s", Device::Linux, vec![workspace("s-w1", None, None)], 100.0);
        assert!(kept.take_direct(Some((&server, BOX)), 100.0));
        let shown = kept.provisional(200.0);
        assert_eq!(shown.len(), 1);
        assert!((shown[0].publication.modified - 200.0).abs() < f64::EPSILON);
        assert!((shown[0].answered - 100.0).abs() < f64::EPSILON);
        assert!(kept.provisional(100.0 + KEEP).is_empty());
        assert!(kept.take_direct(None, 100.0 + KEEP), "an old one is let go");
        assert!(!kept.take_direct(None, 100.0 + KEEP));
    }

    #[test]
    fn a_server_shown_as_kept_is_unheard_until_a_newer_snapshot_takes_its_place() {
        let server = |modified| {
            let mut server = publication("mac-s", Device::Mac, Vec::new(), modified);
            server.snapshot.prefix = "s".into();
            server
        };
        let kept = [Unheard {
            record: "mac-s".into(),
            shown: [200.0, 100.0],
        }];
        let all = HashSet::from(["s".to_owned()]);
        assert_eq!(unheard(&[server(200.0)], &kept), all);
        assert_eq!(unheard(&[server(100.0)], &kept), all, "it did not answer");
        assert!(unheard(&[server(150.0)], &kept).is_empty(), "iCloud has a newer one");
        assert!(unheard(&[server(200.0)], &[]).is_empty(), "it answered");
    }

    #[test]
    fn the_file_moves_out_of_the_caches_once() {
        let home = std::env::temp_dir().join(format!("kept-home-{}", std::process::id()));
        let before = home.join("Library/Caches/servers.json");
        std::fs::create_dir_all(before.parent().unwrap()).unwrap();
        std::fs::write(&before, "old").unwrap();
        let path = placed(&home);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert!(!before.exists());
        std::fs::write(&before, "older").unwrap();
        assert_eq!(std::fs::read_to_string(placed(&home)).unwrap(), "old");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn what_is_kept_survives_the_file() {
        let folder = std::env::temp_dir().join(format!("kept-{}", std::process::id()));
        let path = folder.join("servers.json");
        let mut kept = Kept::default();
        let mut server = publication("mac-s", Device::Linux, Vec::new(), 7.0);
        server.snapshot.prefix = "s".into();
        assert!(kept.is_new_linux(&server, BOX));
        kept.take_direct(Some((&server, BOX)), 7.0);
        assert!(!kept.is_new_linux(&server, BOX));
        assert!(kept.is_new_linux(&server, Fingerprint([8; 32])), "another certificate");
        let mut said = [publication(
            "mac-a",
            Device::Mac,
            vec![workspace("a-1", Some("box"), Some("s-w1"))],
            1.0,
        )];
        kept.settle_served(&mut said);
        kept.write(&path);
        let read = Kept::read(&path);
        assert_eq!(read.provisional(8.0).len(), 1);
        assert_eq!(read.linux_servers(), [("s".to_owned(), BOX)]);
        assert_eq!(read.served, kept.served);
        assert!(Kept::read(&folder.join("missing.json")).provisional(8.0).is_empty());
        let _ = std::fs::remove_dir_all(folder);
    }
}
