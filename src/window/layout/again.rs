//! One document of a window that opens again after the user closed it (E563), by the record a layout keeps of it.

use std::cell::RefCell;

use ide_core::settings::{Settings, keys};
use ide_layout::{Tab, Untitled};

use super::{Document, Documents, Restoring, reopenable};
use crate::editor::Whereabouts;
use crate::window::{TabKind, WindowController, tabs};

impl Restoring<'_> {
    /// How `document`, which the user closes, opens again; none for a welcome page, a text without a file, whose copy
    /// goes with it, and a kind without a record.
    pub(in crate::window) fn kept_closed(&self, document: &tabs::Document) -> Option<Tab> {
        let (id, kind, key) = (document.id, document.kind, document.key());
        match kind {
            TabKind::Welcome => None,
            TabKind::Editor | TabKind::Agent => {
                reopenable(self.controller, id, kind, key.as_deref()).filter(|tab| !tab.is::<Untitled>())
            }
            _ => (self.controller.context().beyond().documents).kept_closed(self.controller, id, kind, key.as_deref()),
        }
    }

    /// Opens `tab` again where the window's open target says, a file with the user back at `place`; nothing for one
    /// that is gone.
    pub(in crate::window) fn open_closed(&self, tab: &Tab, place: Option<&Whereabouts>) {
        let controller = self.controller;
        let root = (controller.folder().project_root()).unwrap_or_else(ide_core::paths::home);
        let size = Settings::load_user().get(&keys::FONT_SIZE);
        let mut editor = |controller: &WindowController, document: Document| {
            let Document::File(path) = document else { return false };
            let restoring = controller.restoring();
            let Some(id) = restoring.restore_editor(path, size) else {
                return false;
            };
            restoring.allow_restored_preview(id);
            restoring.skip_when_gone(id);
            if let Some(place) = place.cloned() {
                let editors = controller.context().editor();
                crate::editor::with_opened(editors, controller, path, move |view| {
                    crate::editor::return_to(view, &place);
                });
            }
            true
        };
        let opener = Documents {
            root: &root,
            trusted: self.trusts_folder() || controller.context().beyond().documents.needs_no_trust(tab),
            editor: RefCell::new(&mut editor),
        };
        opener.open(controller, tab);
    }

    /// Whether what the folder configures may run. A remote workspace's terminals and agents run on its machine, so
    /// they come back without trust here.
    pub(super) fn trusts_folder(&self) -> bool {
        self.controller.folder().is_trusted() || crate::window::remote_of(self.controller).is_some()
    }
}
