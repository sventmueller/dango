//! What the Git panels of every workspace share beside the panels themselves.

use std::cell::RefCell;

use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::Workspace;
use objc2::Message;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSPopUpButton, NSToolbarItem};
use objc2_foundation::NSObject;

use crate::diff_tab::DiffTab;
use crate::history_tab::HistoryTab;
use crate::prompts::Prompts;

/// The open tabs with diffs and with the histories of files, the branch items in the toolbars, and git's questions.
#[derive(Default)]
pub(crate) struct Shared {
    pub(crate) diff_tabs: Registry<Weak<DiffTab>>,
    pub(crate) history_tabs: Registry<Weak<HistoryTab>>,
    pub(crate) toolbar_items: RefCell<Vec<Shown>>,
    #[cfg(feature = "messages")]
    pub(crate) message_runs: ide_ui_common::registry::Serial,
    /// git's questions during the fetches, pulls and pushes the user started (E362).
    pub(crate) prompts: Prompts,
}

/// A tab that answers from worker threads find by its id.
pub(crate) trait Registered: Message + Sized {
    fn registry(shared: &Shared) -> &Registry<Weak<Self>>;
}

impl Registered for DiffTab {
    fn registry(shared: &Shared) -> &Registry<Weak<DiffTab>> {
        &shared.diff_tabs
    }
}

impl Registered for HistoryTab {
    fn registry(shared: &Shared) -> &Registry<Weak<HistoryTab>> {
        &shared.history_tabs
    }
}

/// The branch item of one toolbar.
pub(crate) struct Shown {
    pub(crate) item: Weak<NSToolbarItem>,
    pub(crate) popup: Weak<NSPopUpButton>,
    pub(crate) controller: Workspace,
    /// What fills the pull-down's branches as it opens, which the menu holds weakly.
    pub(crate) _menu: Retained<NSObject>,
}

impl Shared {
    /// Whether the branch of `controller`'s workspace shows in the toolbar of a window in front on screen.
    pub(crate) fn shows_branch(&self, controller: Workspace) -> bool {
        self.toolbar_items
            .borrow()
            .iter()
            .filter(|shown| shown.controller == controller)
            .filter_map(|shown| shown.popup.load())
            .any(|popup| {
                popup
                    .window()
                    .is_some_and(|window| ide_ui_common::util::window_in_front(&window))
            })
    }
}
