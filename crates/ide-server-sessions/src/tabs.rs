//! The tabs servers keep as the app follows them (docs/phase-30.md, E439), without their windows: which of the app's
//! tabs is which of a server's, what a new list asks of the windows ([`plan`]), when a list is read again and the closes
//! on their way to a server ([`closes`]).

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub mod closes;
mod list_reads;
pub mod plan;

pub use list_reads::{Came, ListReads};
use plan::{Closing, Kept};
pub use plan::{Local, SERVED};

/// How an agent tab of a workspace the server keeps starts its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabStart {
    /// As the server's tab of this id.
    Kept(String),
    /// As a new tab of server workspace `workspace`; `title` names the one that continues a past conversation.
    Open {
        workspace: String,
        agent: &'static str,
        title: Option<String>,
    },
}

/// Which of the app's tabs shows which of a server's, with what both sides agreed on last.
#[derive(Default)]
pub struct Bindings {
    kept: RefCell<Kept>,
    /// Counts what bound a tab apart from a read, so a list read before it is read again.
    epoch: Cell<u64>,
    /// The machine of each tab a remote workspace's server keeps, by the stand-ins folder.
    hosted: RefCell<HashMap<String, PathBuf>>,
}

impl Bindings {
    /// What the Mac keeps of the server's tabs between two reads.
    pub fn kept(&self) -> Ref<'_, Kept> {
        self.kept.borrow()
    }

    pub fn kept_mut(&self) -> RefMut<'_, Kept> {
        self.kept.borrow_mut()
    }

    /// Counts what bound or closed a tab apart from a read.
    pub fn epoch(&self) -> u64 {
        self.epoch.get()
    }

    /// Has a list asked for before now read again.
    pub fn changed(&self) {
        self.epoch.set(self.epoch.get() + 1);
    }

    pub fn tab_of(&self, local: &Local) -> Option<String> {
        self.kept.borrow().tab_of(local)
    }

    /// The Mac tab that shows the server's tab `id`.
    pub fn local_of(&self, id: &str) -> Option<Local> {
        self.kept.borrow().bound.get(id).cloned()
    }

    /// Whether another agent opened the tab `local` shows.
    pub fn is_led(&self, local: &Local) -> bool {
        let kept = self.kept.borrow();
        kept.tab_of(local).is_some_and(|id| kept.led.contains(&id))
    }

    /// The stand-ins folder of the machine whose server keeps the tab `id`; `None` for one of the app's.
    pub fn host_of(&self, id: &str) -> Option<PathBuf> {
        self.hosted.borrow().get(id).cloned()
    }

    /// Notes that the tab `id` is one of the server of the machine whose stand-ins are in `bin`, or of the app's.
    pub fn hosted(&self, id: &str, bin: Option<&Path>) {
        let mut hosted = self.hosted.borrow_mut();
        match bin {
            Some(bin) => hosted.insert(id.to_owned(), bin.to_path_buf()),
            None => hosted.remove(id),
        };
    }

    /// Notes that `local` shows the server's tab `id` from now on.
    pub fn bind(&self, id: &str, local: Local, title: Option<&str>) {
        let mut kept = self.kept.borrow_mut();
        kept.keys.remove(&local);
        kept.bound.retain(|_, bound| *bound != local);
        kept.bound.insert(id.to_owned(), local);
        if let Some(title) = title {
            kept.titles.insert(id.to_owned(), title.to_owned());
        }
        self.changed();
    }

    /// The key the Mac's tab `local` opens its server tab under: the one an earlier try made, else, for an agent tab,
    /// one of its thread, which a restored tab makes again, else a new one.
    pub fn open_key(&self, local: &Local) -> String {
        let mut kept = self.kept.borrow_mut();
        if let Some(key) = kept.key_of(local) {
            return key;
        }
        let key = format!("terminal-{}", ide_thread::ThreadId::new());
        kept.keys.insert(local.clone(), key.clone());
        key
    }

    /// The open of `local` under its key was refused, as for a tab closed since: the next try opens a new tab.
    pub fn open_refused(&self, local: &Local) {
        let fresh = format!("open-{}", ide_thread::ThreadId::new());
        self.kept.borrow_mut().keys.insert(local.clone(), fresh);
    }

    /// The close of the server's tab `local` shows, which its server is to take.
    pub fn closing_of(&self, local: &Local) -> Option<Closing> {
        let kept = self.kept.borrow();
        let id = kept.tab_of(local)?;
        Some(Closing {
            server: self.host_of(&id),
            workspace: kept.workspace_of(&id).unwrap_or_default(),
            id,
        })
    }

    /// Notes that the Mac closed the tab `closing` names, until its server took that.
    pub fn close(&self, closing: &Closing) {
        self.hosted.borrow_mut().remove(&closing.id);
        let mut kept = self.kept.borrow_mut();
        kept.bound.remove(&closing.id);
        kept.titles.remove(&closing.id);
        if kept.closing.insert(closing.clone()) {
            self.changed();
        }
    }

    /// Lets go of what `server`, which lost the tabs it kept, bound and had to close.
    pub fn renew(&self, server: Option<&Path>) -> Vec<Closing> {
        let of_server: Vec<String> = {
            let hosted = self.hosted.borrow();
            (self.kept.borrow().bound.keys())
                .filter(|id| hosted.get(*id).map(PathBuf::as_path) == server)
                .cloned()
                .collect()
        };
        let mut kept = self.kept.borrow_mut();
        for id in &of_server {
            kept.bound.remove(id);
            kept.titles.remove(id);
        }
        kept.remove_closes(|closing| closing.server.as_deref() == server)
    }
}
