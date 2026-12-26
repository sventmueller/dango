//! The machines' snapshots as iCloud and the servers brought them, with what is kept of the servers between launches:
//! which of them show, and which servers said with theirs that a tab is gone.

use std::collections::HashSet;
use std::path::PathBuf;

use ide_companion::{Publication, Session, Snapshots, Source, mac_prefix};
use ide_wire_net::Fingerprint;
use splat_i18n::{t, tf};

use crate::records::Published;
use crate::server_cache::{Kept, Unheard, unheard, with_query};
use crate::words::pairings_lost;

/// Every snapshot known, by its record.
#[derive(Default)]
pub(crate) struct Records {
    /// The name of this app, whose machines need no further one.
    own: &'static str,
    /// Where `kept` is written; `None` for the demo.
    file: Option<PathBuf>,
    publications: Vec<Publication>,
    kept: Kept,
    /// The records shown from what was kept until their server answers or all were tried, with when each last answered.
    provisional: Vec<(String, f64)>,
    /// The records shown from what was kept whose servers did not answer in this run.
    unheard: Vec<Unheard>,
    /// The prefixes of the servers whose lists the outbox knows.
    answering: HashSet<String>,
    /// `kept` holds snapshots its file does not yet.
    unwritten: bool,
    /// A machine reports that the list lacks, as this version of the app cannot read what it wrote.
    too_new: bool,
    /// Paired servers were lost with damaged data, so the list may lack one.
    pairings_lost: bool,
}

/// What stands in place of a list without machines.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Empty {
    pub(crate) symbol: &'static str,
    pub(crate) title: &'static str,
    pub(crate) why: String,
    /// Whether it offers to pair a server.
    pub(crate) pairs: bool,
}

impl Records {
    pub(crate) fn new(own: &'static str) -> Records {
        Records {
            own,
            ..Records::default()
        }
    }

    /// The servers' snapshots kept in `file` from before, which show until the first direct read says which still
    /// answer; `None` where there are none.
    pub(crate) fn start(&mut self, file: PathBuf, now: f64) -> Option<Snapshots> {
        self.kept = Kept::read(&file);
        self.file = Some(file);
        let shown = self.kept.provisional(now);
        if shown.is_empty() {
            return None;
        }
        for shown in shown {
            let record = shown.publication.record.clone();
            self.provisional.push((record.clone(), shown.answered));
            self.unheard.push(Unheard {
                record: record.clone(),
                shown: [shown.publication.modified, shown.answered],
            });
            Publication::take_in(&mut self.publications, &record, Some(shown.publication));
        }
        Some(self.active(now))
    }

    /// Takes in what a query of iCloud `found`; a machine whose record cannot be read keeps what it reported before
    /// until that is too old.
    pub(crate) fn queried(&mut self, found: Published, now: f64) -> Snapshots {
        let unreadable = found.unreadable;
        let (unread, known): (Vec<_>, Vec<_>) = (std::mem::take(&mut self.publications).into_iter())
            .partition(|known| unreadable.iter().any(|(record, _)| *record == known.record));
        self.publications = with_query(known, found.read);
        self.publications.extend(unread);
        self.publications.retain(|known| known.is_active(now));
        let too_new = unreadable.iter().any(|(record, modified)| {
            Publication::fresh_at(*modified, now) && !self.publications.iter().any(|known| known.record == *record)
        });
        if too_new && !self.too_new {
            crate::diag::failed("reading a machine's snapshot", &"this version does not know its form");
        }
        self.too_new = too_new;
        self.active(now)
    }

    /// Notes whether paired servers were `lost` with damaged data and the user still has to hear of it.
    pub(crate) fn set_pairings_lost(&mut self, lost: bool) {
        self.pairings_lost = lost;
    }

    /// Why the list may lack machines, `None` where nothing says it does.
    pub(crate) fn lacks(&self) -> Option<String> {
        let too_new = (self.too_new).then(|| {
            t("Ein Rechner nutzt eine neuere Version, die diese App nicht lesen kann. Aktualisiere die App auf diesem iPhone.")
        });
        let lost = self.pairings_lost.then(pairings_lost);
        let parts: Vec<&str> = lost.into_iter().chain(too_new).collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// What stands in place of the list while it has no machine: a server the app lost or cannot read is not said to be
    /// one never paired.
    pub(crate) fn empty(&self) -> Empty {
        let Some(why) = self.lacks() else {
            return Empty {
                symbol: "server.rack",
                title: t("Noch kein Server verbunden"),
                why: tf(
                    "Ein Mac mit {} verbindet sich von selbst, sobald dort unter Einstellungen > Allgemein „Mit der iPhone-App verbinden“ eingeschaltet ist. Einen Linux-Server koppelst du hier.",
                    &[self.own],
                ),
                pairs: true,
            };
        };
        let (symbol, title) = if self.pairings_lost {
            ("server.rack", t("Kopplungen nicht lesbar"))
        } else {
            ("arrow.down.app", t("Arbeitsbereiche nicht lesbar"))
        };
        Empty {
            symbol,
            title,
            why,
            pairs: self.pairings_lost,
        }
    }

    /// `said`, why iCloud could not be read, with what else the empty list lacks.
    pub(crate) fn unreachable(&self, said: &str) -> String {
        match self.lacks() {
            Some(lacks) => format!("{said}\n\n{lacks}"),
            None => said.to_owned(),
        }
    }

    /// Puts the snapshot of record `record`, read by name, into those shown; `None` takes it out.
    pub(crate) fn take_in(&mut self, record: &str, found: Option<Publication>, now: f64) -> Snapshots {
        Publication::take_in(&mut self.publications, record, found);
        self.publications.retain(|known| known.is_active(now));
        self.active(now)
    }

    /// Drops the machines that have not reported for too long; `None` while there is none.
    pub(crate) fn expire(&mut self, now: f64) -> Option<Snapshots> {
        let before = self.publications.len();
        self.publications.retain(|known| known.is_active(now));
        (self.publications.len() != before).then(|| self.active(now))
    }

    /// Takes in what the server with certificate `server` answered to a direct read.
    pub(crate) fn answered(&mut self, publication: Publication, server: Fingerprint, now: f64) -> Snapshots {
        let new = self.kept.is_new_linux(&publication, server);
        self.unwritten |= self.kept.take_direct(Some((&publication, server)), now);
        if new {
            // Before anything can be sent there: that iCloud does not lead to it has to outlast the app.
            self.write();
        }
        let record = publication.record.clone();
        self.provisional.retain(|(shown, _)| *shown != record);
        self.unheard.retain(|kept| kept.record != record);
        self.take_in(&record, Some(publication), now)
    }

    /// Every paired server was tried: one shown from before that did not answer counts from when it last did, so it
    /// goes once that is too long ago.
    pub(crate) fn settled(&mut self) {
        for (record, answered) in std::mem::take(&mut self.provisional) {
            if let Some(shown) = self.publications.iter_mut().find(|shown| shown.record == record) {
                shown.modified = answered;
            }
        }
    }

    /// The Linux servers known from before, which iCloud does not lead to.
    pub(crate) fn linux_servers(&self) -> Vec<(String, Fingerprint)> {
        self.kept.linux_servers()
    }

    /// Writes what the direct reads brought since the last time, to keep it for the next launch.
    pub(crate) fn write(&mut self) {
        if std::mem::take(&mut self.unwritten)
            && let Some(file) = &self.file
        {
            self.kept.write(file);
        }
    }

    /// The sessions of `shown` and the servers that answered with them, where the snapshots are `new` or another server
    /// answered since: only one that did says with its list that a tab is closed.
    pub(crate) fn told(&mut self, shown: &Snapshots, new: bool) -> Option<(Vec<Session>, HashSet<String>)> {
        let unheard = unheard(&self.publications, &self.unheard);
        let workspaces = shown.workspaces();
        let answering: HashSet<String> = (workspaces.iter())
            .map(|workspace| mac_prefix(&workspace.id).to_owned())
            .filter(|prefix| !unheard.contains(prefix))
            .collect();
        let before = std::mem::replace(&mut self.answering, answering.clone());
        (new || before != answering).then(|| {
            let sessions = (workspaces.iter())
                .flat_map(|workspace| shown.sessions(&workspace.id))
                .collect();
            (sessions, answering)
        })
    }

    /// The snapshots the list shows, after noting and filling in the ids servers show the Macs' remote workspaces by.
    fn active(&mut self, now: f64) -> Snapshots {
        if self.kept.settle_served(&mut self.publications)
            && let Some(file) = &self.file
        {
            self.kept.write(file);
        }
        Snapshots::active(&self.publications, now, self.own)
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{Device, Status};

    use super::super::samples::{machine, session, workspace};
    use super::*;

    const BOX: Fingerprint = Fingerprint([7; 32]);

    fn server(modified: f64) -> Publication {
        let mut server = machine(
            "s",
            modified,
            vec![workspace("s-w1")],
            vec![session("s-w1", "s-a1", Status::Idle)],
        );
        server.snapshot.device = Device::Linux;
        server
    }

    fn names(shown: &Snapshots) -> Vec<String> {
        shown.workspaces().into_iter().map(|workspace| workspace.id).collect()
    }

    /// What a query brings that can read all it `found`.
    fn read(found: Vec<Publication>) -> Published {
        Published {
            read: found,
            ..Published::default()
        }
    }

    /// Runs `test` with a file of its own that is gone afterwards.
    fn with_file(name: &str, test: impl FnOnce(PathBuf)) {
        let folder = std::env::temp_dir().join(format!("records-{name}-{}", std::process::id()));
        test(folder.join("servers.json"));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_server_shows_at_the_next_launch_and_says_a_tab_is_gone_only_once_it_answers() {
        with_file("launch", |file| {
            let mut first = Records::new("App");
            assert!(first.start(file.clone(), 100.0).is_none(), "nothing kept yet");
            first.answered(server(100.0), BOX, 100.0);
            drop(first);
            let mut next = Records::new("App");
            assert!(next.linux_servers().is_empty());
            let shown = next.start(file, 1000.0).unwrap();
            assert_eq!(names(&shown), ["s-w1"], "a new server is kept at once");
            assert_eq!(next.linux_servers(), [("s".to_owned(), BOX)]);
            let (sessions, answering) = next.told(&shown, true).unwrap();
            assert_eq!((sessions.len(), answering.len()), (1, 0));
            assert!(next.told(&shown, false).is_none(), "nothing new to tell");
            let shown = next.answered(server(1010.0), BOX, 1010.0);
            let (_, answering) = next.told(&shown, false).unwrap();
            assert!(answering.contains("s"));
        });
    }

    #[test]
    fn a_kept_server_that_does_not_answer_goes_once_all_were_tried() {
        with_file("silent", |file| {
            let mut first = Records::new("App");
            first.start(file.clone(), 100.0);
            first.answered(server(100.0), BOX, 100.0);
            let mut next = Records::new("App");
            next.start(file, 1000.0);
            assert!(next.expire(1001.0).is_none(), "it may still answer");
            next.settled();
            assert!(names(&next.expire(1002.0).unwrap()).is_empty());
            assert!(next.expire(1003.0).is_none());
        });
    }

    #[test]
    fn a_failed_read_keeps_the_machines_until_they_expire() {
        let mut records = Records::new("App");
        let mac = machine("m", 100.0, vec![workspace("m-1")], Vec::new());
        assert_eq!(names(&records.queried(read(vec![mac]), 110.0)), ["m-1"]);
        assert!(records.expire(200.0).is_none());
        assert!(names(&records.expire(300.0).unwrap()).is_empty());
    }

    #[test]
    fn a_machine_whose_record_cannot_be_read_stays_until_it_is_old_and_is_then_told_of() {
        let mut records = Records::new("App");
        let mac = machine("m", 100.0, vec![workspace("m-1")], Vec::new());
        records.queried(read(vec![mac]), 110.0);
        let unreadable = |modified| Published {
            read: Vec::new(),
            unreadable: vec![("mac-m".to_owned(), modified)],
        };
        assert_eq!(names(&records.queried(unreadable(120.0), 130.0)), ["m-1"]);
        assert_eq!(records.lacks(), None, "what it reported still shows");
        assert!(names(&records.queried(unreadable(290.0), 300.0)).is_empty());
        assert!(records.lacks().is_some());
        let empty = records.empty();
        assert_eq!((empty.title, empty.pairs), ("Arbeitsbereiche nicht lesbar", false));
        records.queried(unreadable(290.0), 900.0);
        assert_eq!(records.lacks(), None, "it no longer runs");
    }

    #[test]
    fn a_list_that_lost_its_servers_does_not_say_that_none_was_paired_yet() {
        let mut records = Records::new("App");
        let new = records.empty();
        assert_eq!((new.title, new.pairs), ("Noch kein Server verbunden", true));
        assert!(new.why.contains("App"));
        assert_eq!(records.unreachable("Offline"), "Offline");

        records.set_pairings_lost(true);
        let lost = records.empty();
        assert_eq!((lost.title, lost.pairs), ("Kopplungen nicht lesbar", true));
        assert_eq!(lost.why, pairings_lost());
        assert_eq!(
            records.lacks().as_deref(),
            Some(pairings_lost()),
            "also below a list with other machines"
        );
        let said = records.unreachable("Offline");
        assert!(said.starts_with("Offline") && said.ends_with(pairings_lost()));

        records.set_pairings_lost(false);
        assert_eq!(records.empty(), new);
    }

    #[test]
    fn a_list_tells_of_lost_servers_and_of_a_machine_too_new_together() {
        let mut records = Records::new("App");
        records.set_pairings_lost(true);
        let unreadable = Published {
            read: Vec::new(),
            unreadable: vec![("mac-m".to_owned(), 100.0)],
        };
        records.queried(unreadable, 110.0);
        let empty = records.empty();
        assert_eq!((empty.title, empty.pairs), ("Kopplungen nicht lesbar", true));
        assert!(empty.why.starts_with(pairings_lost()) && empty.why.len() > pairings_lost().len());
    }

    #[test]
    fn a_query_keeps_a_server_read_directly_and_what_was_read_by_name_since() {
        let mac = |modified, id| machine("m", modified, vec![workspace(id)], Vec::new());
        let mut records = Records::new("App");
        records.answered(server(100.0), BOX, 100.0);
        records.take_in("mac-m", Some(mac(105.0, "m-new")), 105.0);
        let shown = records.queried(read(vec![mac(101.0, "m-old")]), 106.0);
        let mut shown = names(&shown);
        shown.sort();
        assert_eq!(shown, ["m-new", "s-w1"]);
        assert_eq!(
            names(&records.take_in("mac-m", None, 107.0)),
            ["s-w1"],
            "its record is gone"
        );
    }
}
