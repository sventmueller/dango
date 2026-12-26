//! Opening a folder in a window that shows another one (E56): the new folder takes the old one's place in the window
//! and its tabs; if that would lose unsaved changes or stop what runs in any of its tabs, a sheet offers a new window
//! instead, closing everything, or cancelling.

use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadOnly;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn};
use splat_i18n::{t, tf};

use super::{Folder, folder_name};
use crate::editor::Again;
use crate::window::{WindowController, layout};
use ide_window_model::closing::{Losses, Replaces, replaces};

/// What closing what `controller`'s window shows would lose.
pub(in crate::window) fn losses_of(controller: &WindowController) -> Losses {
    let mut running = ide_ui_agent::running_in(controller);
    running.extend(controller.context().beyond().terminals.running_in(controller));
    running.extend(controller.context().beyond().orders.would_pause(controller));
    Losses {
        unsaved: crate::editor::unsaved_in(controller),
        running,
    }
}

impl Folder<'_> {
    /// Shows `folder` in this window in place of its own folder: at once when nothing would be lost, else after the
    /// sheet that asks. A window that waits for the answer to a sheet keeps its folder, and `folder` gets a window of
    /// its own, since replacing would answer that sheet for the user.
    pub(crate) fn open_in_place(&self, folder: PathBuf) {
        let Some(window) = self.controller.window() else { return };
        let this = objc2::rc::Weak::from(self.controller);
        let wanted = folder.clone();
        let again: Again = Rc::new(move |_| {
            if let Some(this) = this.load() {
                this.folder().open_in_place(wanted.clone());
            }
        });
        if !crate::editor::settled(
            self.controller.context().editor(),
            std::slice::from_ref(self.controller),
            &again,
        ) {
            return;
        }
        let mut losses = Losses::default();
        match replaces(window.attachedSheet().is_some(), || {
            losses = losses_of(self.controller);
            !losses.is_empty()
        }) {
            Replaces::Beside => return open_beside(self.controller, folder),
            Replaces::AtOnce => return self.replace_project(folder),
            Replaces::Asks => {}
        }
        let old = self.project().map(|p| folder_name(&p)).unwrap_or_default();
        let this = objc2::rc::Weak::from(self.controller);
        Alert::new(
            self.controller.mtm(),
            &tf("„{}“ statt „{}“ öffnen?", &[&folder_name(&folder), &old]),
        )
        .warning()
        .informative(&losses.detail())
        .button(t("In neuem Fenster öffnen"), Role::Plain)
        .button(t("Alles schließen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            let Some(this) = this.load() else { return };
            if response == NSAlertFirstButtonReturn {
                open_beside(&this, folder);
            } else if response == NSAlertSecondButtonReturn {
                // Replacing may wait for the disk, during which nothing saves what the user gave up.
                crate::editor::discard_changes(&*this);
                this.folder().replace_project(folder);
            }
        });
    }

    /// Closes what the window shows of its folder, keeping the folder's layout for next time, and opens `folder`
    /// with its own layout in the tab in front; the other tabs close. Closing a document ends its terminal or agent
    /// session.
    fn replace_project(&self, folder: PathBuf) {
        let controller = self.controller;
        let target = folder.clone();
        let ids: Vec<_> = (controller.tabs().ids().into_iter())
            .map(|id| (controller, id))
            .collect();
        if !controller.context().beyond().server_tabs.may_go(
            controller,
            &ids,
            Box::new(move |controller| controller.folder().replace_project(target)),
        ) {
            return;
        }
        layout::save(self.controller);
        crate::editor::discard_changes(self.controller);
        self.controller.tabs().clear();
        self.closes();
        self.set_project(Some(folder));
        self.controller.restoring().open_layout();
        if self.controller.tabs().ids().is_empty() {
            crate::window::welcome::open(self.controller);
        }
        crate::window::record::changed();
    }
}

/// Opens `folder` in a window of its own beside `controller`'s.
fn open_beside(controller: &WindowController, folder: PathBuf) {
    let opened = WindowController::open_new(controller.context(), controller.mtm(), Some(folder));
    opened.restoring().open_layout();
}
