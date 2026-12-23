//! Workspaces on an added server: made there in a folder the user picks from the server's folders, and shown as a
//! remote workspace whose copy on this Mac is made only now, in a folder of that server and workspace (E207, E385).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_remote::Target;
use ide_ui_workspaces::browse::{Browse, FolderBrowser, Folders};
use ide_wire::{Call, NewWorkspace, Reply, WorkspaceEntry};
use objc2::rc::{Retained, Weak};
use splat_i18n::t;

use crate::context::AppContext;
use crate::server_workspaces::Failure;
use crate::window::WindowController;

/// Shows workspace `entry` of server `key` in `front`'s group, its copy made the first time.
pub(crate) fn open_entry(front: &WindowController, key: &str, entry: &WorkspaceEntry) {
    let cx = Rc::clone(front.context());
    let Some(server) = cx.servers().target(key) else {
        return;
    };
    let target = Target {
        folder: entry.folder.to_string_lossy().into_owned(),
        ..server
    };
    let (key, id, made) = (key.to_owned(), entry.id.clone(), target.clone());
    crate::window::workspaces::open_remote(front, target, move || cx.remotes().of_server(made, &key, &id));
}

/// Lets the user pick a folder on server `key` in a sheet of `controller`'s window, makes a workspace there and shows
/// it.
pub(crate) fn create_in(controller: &WindowController, key: &str) {
    let Some(window) = controller.window() else { return };
    let cx = Rc::clone(controller.context());
    let picker = Rc::new(Picker {
        cx: Rc::downgrade(&cx),
        key: key.to_owned(),
        owner: Weak::from(controller),
    });
    let shown = Rc::clone(&picker);
    let title = splat_i18n::tf("Neuer Arbeitsbereich auf {}", &[key]);
    picker.load(
        None,
        Box::new(move |folders| {
            let Some(folders) = folders else { return };
            let Some(cx) = shown.cx.upgrade() else { return };
            let browser = ide_ui_workspaces::browse::browse(&window, &title, folders, shown.clone());
            *cx.server_browsing().0.borrow_mut() = Some(browser);
        }),
    );
}

/// What the folder sheet of a new workspace on an added server asks of the app.
struct Picker {
    cx: std::rc::Weak<AppContext>,
    key: String,
    owner: Weak<WindowController>,
}

impl Browse for Picker {
    fn load(&self, folder: Option<PathBuf>, then: Box<dyn FnOnce(Option<Folders>)>) {
        let Some(cx) = self.cx.upgrade() else { return };
        let then = RefCell::new(Some(then));
        let call = Call::BrowseFolders { folder };
        crate::server_workspaces::ask_on(&cx, Some(self.key.clone()), call, move |_, answer| {
            if let Some(then) = then.borrow_mut().take() {
                then(folders(answer));
            }
        });
    }

    fn chosen(&self, folder: PathBuf, new: bool) {
        let Some(cx) = self.cx.upgrade() else { return };
        let new = NewWorkspace {
            folder,
            name: None,
            make_folder: new,
            trust: false,
        };
        let (owner, key) = (self.owner.clone(), self.key.clone());
        super::create(&cx, &self.key, new, move |_, entry| {
            if let Some(owner) = owner.load() {
                open_entry(&owner, &key, &entry);
            }
        });
    }

    fn closed(&self) {
        if let Some(cx) = self.cx.upgrade() {
            let browser: Option<Retained<FolderBrowser>> = cx.server_browsing().0.borrow_mut().take();
            // The sheet's own action is still running; the browser goes once it returned.
            if let Some(browser) = browser {
                crate::util::after_frame(move || drop(browser));
            }
        }
    }
}

/// The folders a server gave, after telling the user why there are none.
fn folders(answer: Result<Reply, Failure>) -> Option<Folders> {
    let failure = match answer {
        Ok(Reply::Folders(list)) => {
            return Some(Folders {
                folder: list.folder,
                shown: list.shown,
                parent: list.parent,
                folders: list.folders,
            });
        }
        Ok(other) => Failure::unexpected(&other),
        Err(failure) => failure,
    };
    crate::server_workspaces::failed(t("Die Ordner des Servers ließen sich nicht lesen"), &failure);
    None
}

#[cfg(test)]
mod tests;
