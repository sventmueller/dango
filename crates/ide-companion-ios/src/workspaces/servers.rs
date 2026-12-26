//! The servers the list reads directly (E304) and what it keeps of them between launches (E306).

use std::sync::Arc;

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_companion::Snapshots;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIDevice;

use super::{WorkspacesController, now};
use crate::appearance::guarded;
use crate::context::with_cloud;
use crate::direct::{Heard, Pairings};
use crate::link;

impl WorkspacesController {
    /// Shows the servers' snapshots kept from before, until the first direct read says which still answer.
    pub(super) fn show_kept(&self) {
        let Some(path) = crate::server_cache::path() else {
            return;
        };
        let shown = self.ivars().records.borrow_mut().start(path, now());
        if let Some(shown) = shown {
            self.show_active(shown);
        }
    }

    /// Tells the outbox the sessions of `found`, when they are `new` or another server answered: only one that did says
    /// with its list that a tab is closed.
    pub(super) fn tell_outbox(&self, found: &Snapshots, new: bool) {
        if self.ivars().demo {
            return;
        }
        let told = self.ivars().records.borrow_mut().told(found, new);
        if let Some((sessions, answering)) = told {
            crate::deliver::readdress(self.mtm(), sessions, answering);
        }
    }

    /// Takes in the servers a Mac handed this iPhone, reads them directly once a new one came, and leaves the Macs this
    /// iPhone's key for those to come.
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
        let linux = self.ivars().records.borrow().linux_servers();
        crate::worker::run("companion-direct", move || {
            // Servers that cannot be read now are not gone, so none is forgotten.
            if let Ok(Pairings { servers, lost }) = crate::direct::pairings() {
                on_main(Arc::clone(&this), move |list| list.pairings_lost(lost));
                crate::direct::were_direct_only(&linux, &servers);
                crate::direct::read_all(&servers, ide_product::VERSION, now, |heard| {
                    on_main(Arc::clone(&this), move |list| list.heard(heard));
                });
            }
            on_main(this, WorkspacesController::round_over);
        });
    }

    /// Notes whether paired servers were `lost` with damaged data.
    fn pairings_lost(&self, lost: bool) {
        self.ivars().records.borrow_mut().set_pairings_lost(lost);
        self.show_lacks();
    }

    /// Shows what a direct read found of a server.
    fn heard(&self, heard: Heard) {
        match heard {
            Heard::Answered(publication, server) => {
                let record = publication.record.clone();
                let active = (self.ivars().records.borrow_mut()).answered(*publication, server, now());
                self.show_active(active);
                crate::deliver::answers(self.mtm(), record);
            }
            Heard::Silent(record) => {
                if let Some(record) = record {
                    crate::deliver::silent(self.mtm(), &record);
                }
            }
            Heard::Settled => {
                self.ivars().records.borrow_mut().settled();
                crate::deliver::settled(self.mtm());
            }
        }
        if !self.expire()
            && let Some(table) = self.tableView()
        {
            table.reloadData();
        }
    }

    /// Writes what a round of direct reads brought to keep it for the next launch, and lets the prompts that are due
    /// go, whichever server answered.
    fn round_over(&self) {
        self.ivars().records.borrow_mut().write();
        crate::deliver::pump(self.mtm());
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
