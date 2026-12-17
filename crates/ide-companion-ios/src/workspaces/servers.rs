//! The servers the list reads directly (E304) and what it keeps of them between launches (E306).

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_companion::{Publication, Snapshots};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};

use super::WorkspacesController;
use crate::app::with_cloud;
use crate::link;
use crate::look::guarded;

impl WorkspacesController {
    /// Shows the servers' snapshots kept from before, until the first direct read says which still answer.
    pub(super) fn show_kept(&self) {
        let Some(path) = crate::kept::path() else {
            return;
        };
        let kept = crate::kept::Kept::read(&path);
        let now = link::now() / 1000.0;
        let shown = kept.provisional(now);
        *self.ivars().kept.borrow_mut() = kept;
        if shown.is_empty() {
            return;
        }
        let active = {
            let mut records = self.ivars().publications.borrow_mut();
            let mut provisional = self.ivars().provisional.borrow_mut();
            for shown in shown {
                provisional.push((shown.publication.record.clone(), shown.answered));
                let record = shown.publication.record.clone();
                Publication::take_in(&mut records, &record, Some(shown.publication));
            }
            self.active_of(&mut records, now)
        };
        self.show_active(active);
    }

    /// The snapshots of `records` as the list shows them, after noting and filling in the ids servers show the Macs'
    /// remote workspaces by.
    pub(super) fn active_of(&self, records: &mut [Publication], now: f64) -> Snapshots {
        let mut kept = self.ivars().kept.borrow_mut();
        if kept.settle_served(records)
            && let Some(path) = crate::kept::path()
        {
            kept.write(&path);
        }
        Snapshots::active(records, now, ide_product::NAME)
    }

    /// Takes in the servers a Mac handed this iPhone (E304) and reads them directly once a new one came.
    pub(super) fn take_grants(&self) {
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        with_cloud(mtm, |cloud| {
            link::grants(cloud, move |grants| {
                if grants.is_empty() || !crate::direct::take_grants(&grants) {
                    return;
                }
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || this.load_direct());
                    }
                });
            });
        });
    }

    /// Reads the paired servers that answer directly and shows their snapshots in place of what iCloud brings of them.
    pub(super) fn load_direct(&self) {
        let this = MainThreadBound::new(Weak::from(self), self.mtm());
        let spawned = std::thread::Builder::new()
            .name("companion-direct".into())
            .spawn(move || {
                let servers = crate::direct::saved();
                let found = if servers.is_empty() {
                    Vec::new()
                } else {
                    crate::direct::read_all(&servers, ide_product::VERSION, link::now() / 1000.0)
                };
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || this.took_direct(found));
                    }
                });
            });
        if let Err(error) = spawned {
            eprintln!("companion: cannot reach the servers directly: {error}");
        }
    }

    /// Shows and keeps what a direct read `found`; a server shown from before that did not answer counts from when it
    /// last did, so it goes once that is too long ago.
    fn took_direct(&self, found: Vec<Publication>) {
        let now = link::now() / 1000.0;
        {
            let mut kept = self.ivars().kept.borrow_mut();
            if kept.take_direct(&found, now)
                && let Some(path) = crate::kept::path()
            {
                kept.write(&path);
            }
        }
        let provisional = std::mem::take(&mut *self.ivars().provisional.borrow_mut());
        for (record, answered) in provisional {
            if found.iter().any(|publication| publication.record == record) {
                continue;
            }
            let mut records = self.ivars().publications.borrow_mut();
            if let Some(shown) = records.iter_mut().find(|shown| shown.record == record) {
                shown.modified = answered;
            }
        }
        self.ivars().direct_read.set(true);
        let answered: std::collections::HashSet<String> = found.iter().map(|p| p.record.clone()).collect();
        for publication in found {
            let record = publication.record.clone();
            self.take_in(&record, Some(publication));
        }
        if !self.expire()
            && let Some(table) = self.tableView()
        {
            table.reloadData();
        }
        crate::outbox::deliver::servers(self.mtm(), answered);
    }
}
