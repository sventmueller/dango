//! The servers the list reads directly (E304) and what it keeps of them between launches (E306).

use std::collections::HashSet;
use std::sync::Arc;

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_companion::{Publication, Snapshots, Source};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIDevice;

use super::WorkspacesController;
use crate::app::with_cloud;
use crate::appearance::guarded;
use crate::direct::Heard;
use crate::link;

impl WorkspacesController {
    /// Shows the servers' snapshots kept from before, until the first direct read says which still answer.
    pub(super) fn show_kept(&self) {
        let Some(path) = crate::server_cache::path() else {
            return;
        };
        let kept = crate::server_cache::Kept::read(&path);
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
                self.ivars().unheard.borrow_mut().push(crate::server_cache::Unheard {
                    record: shown.publication.record.clone(),
                    shown: [shown.publication.modified, shown.answered],
                });
                let record = shown.publication.record.clone();
                Publication::take_in(&mut records, &record, Some(shown.publication));
            }
            self.active_of(&mut records, now)
        };
        self.show_active(active);
    }

    /// Tells the outbox the sessions of `found`, when they are `new` or another server answered: only one that did says
    /// with its list that a tab is closed.
    pub(super) fn tell_outbox(&self, found: &Snapshots, new: bool) {
        if self.ivars().demo {
            return;
        }
        let unheard = crate::server_cache::unheard(&self.ivars().publications.borrow(), &self.ivars().unheard.borrow());
        let workspaces = found.workspaces();
        let answering: HashSet<String> = (workspaces.iter())
            .map(|workspace| ide_companion::mac_prefix(&workspace.id).to_owned())
            .filter(|prefix| !unheard.contains(prefix))
            .collect();
        let before = self.ivars().answering.replace(answering.clone());
        if new || before != answering {
            let sessions = (workspaces.iter())
                .flat_map(|workspace| found.sessions(&workspace.id))
                .collect();
            crate::outbox::send::readdress(self.mtm(), sessions, answering);
        }
    }

    /// The snapshots of `records` as the list shows them, after noting and filling in the ids servers show the Macs'
    /// remote workspaces by.
    pub(super) fn active_of(&self, records: &mut [Publication], now: f64) -> Snapshots {
        let mut kept = self.ivars().kept.borrow_mut();
        if kept.settle_served(records)
            && let Some(path) = crate::server_cache::path()
        {
            kept.write(&path);
        }
        Snapshots::active(records, now, ide_product::NAME)
    }

    /// Takes in the servers a Mac handed this iPhone (E304), reads them directly once a new one came, and leaves the
    /// Macs this iPhone's key for those to come.
    pub(super) fn take_grants(&self) {
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        let name = UIDevice::currentDevice(mtm).name().to_string();
        with_cloud(mtm, |cloud| {
            let writing = cloud.clone();
            link::grants(cloud, move |records| {
                let Some(records) = records else { return };
                let granted = crate::direct::take_grants(&records, &name);
                if let Some((record, text)) = granted.notice {
                    link::save_key(&writing, &record, &text);
                }
                if !granted.new {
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

    /// Reads the paired servers directly and shows the snapshot of each that answers, as it does, in place of what
    /// iCloud brings of it.
    pub(super) fn load_direct(&self) {
        let this = Arc::new(MainThreadBound::new(Weak::from(self), self.mtm()));
        let linux = self.ivars().kept.borrow().linux_servers();
        crate::worker::run("companion-direct", move || {
            // Servers that cannot be read now are not gone, so none is forgotten.
            if let Ok(servers) = crate::direct::saved() {
                crate::direct::were_direct_only(&linux, &servers);
                let now = || link::now() / 1000.0;
                crate::direct::read_all(&servers, ide_product::VERSION, now, |heard| {
                    on_main(Arc::clone(&this), move |list| list.heard(heard));
                });
            }
            on_main(this, WorkspacesController::round_over);
        });
    }

    /// Shows what a direct read found of a server.
    fn heard(&self, heard: Heard) {
        match heard {
            Heard::Answered(publication, server) => {
                let now = link::now() / 1000.0;
                let record = publication.record.clone();
                let new = self.ivars().kept.borrow().is_new_linux(&publication, server);
                if (self.ivars().kept.borrow_mut()).take_direct(Some((&publication, server)), now) {
                    self.ivars().unwritten.set(true);
                }
                if new {
                    // Before anything can be sent there: that iCloud does not lead to it has to outlast the app.
                    self.write_kept();
                }
                (self.ivars().provisional.borrow_mut()).retain(|(shown, _)| *shown != record);
                (self.ivars().unheard.borrow_mut()).retain(|kept| kept.record != record);
                self.take_in(&record, Some(*publication));
                crate::outbox::deliver::answers(self.mtm(), record);
            }
            Heard::Silent(record) => {
                if let Some(record) = record {
                    crate::outbox::deliver::silent(self.mtm(), &record);
                }
            }
            Heard::Settled => {
                self.settle_provisional();
                crate::outbox::deliver::settled(self.mtm());
            }
        }
        if !self.expire()
            && let Some(table) = self.tableView()
        {
            table.reloadData();
        }
    }

    /// A server shown from before that did not answer counts from when it last did, so it goes once that is too long
    /// ago.
    fn settle_provisional(&self) {
        let provisional = std::mem::take(&mut *self.ivars().provisional.borrow_mut());
        let mut records = self.ivars().publications.borrow_mut();
        for (record, answered) in provisional {
            if let Some(shown) = records.iter_mut().find(|shown| shown.record == record) {
                shown.modified = answered;
            }
        }
    }

    /// Writes what a round of direct reads brought to keep it for the next launch, and lets the prompts that are due
    /// go, whichever server answered.
    fn round_over(&self) {
        self.write_kept();
        crate::outbox::deliver::pump(self.mtm());
    }

    fn write_kept(&self) {
        if self.ivars().unwritten.replace(false)
            && let Some(path) = crate::server_cache::path()
        {
            self.ivars().kept.borrow().write(&path);
        }
    }
}

/// Runs `work` with the list on the main thread, if it is still there.
fn on_main(
    list: Arc<MainThreadBound<Weak<WorkspacesController>>>,
    work: impl FnOnce(&WorkspacesController) + Send + 'static,
) {
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if let Some(list) = list.get(mtm).load() {
            guarded((), || work(&list));
        }
    });
}
