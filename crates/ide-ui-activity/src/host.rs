//! The app as the activity view reaches it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;

use crate::model::Section;
use crate::popover::Activity;

/// What the activity view asks of the app.
pub trait Host {
    /// The activity view's state in the running app.
    fn state(&self) -> Rc<State>;
    /// What runs, by section: in `workspace`, or everywhere for a list that [`crate::toggle`] opened.
    fn sections(&self, workspace: Option<WorkspaceId>) -> Vec<Section>;
    /// How many things run in `workspace`, for the tooltip of its [`crate::toolbar_item`].
    fn count(&self, workspace: WorkspaceId) -> usize {
        let _ = workspace;
        0
    }
}

/// The activity view in the running app, which the app keeps and hands out through [`Host::state`].
#[derive(Default)]
pub struct State {
    pub(crate) activity: RefCell<Option<Retained<Activity>>>,
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the activity view belongs to; once, before the first window opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

/// The app, unless none is installed, as in the tests of the crates that report changes.
pub(crate) fn host() -> Option<&'static (dyn Host + Sync)> {
    HOST.get().copied()
}
