//! What the parts of the windows keep across windows: the places the user went to, the tasks they ran, the problems
//! panels, the page previews and the rotors of the breakpoints.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use ide_project::site::Site;
use ide_project::tasks::Task;
use ide_ui_common::workspace_host::WindowId;
use ide_ui_editor::EditorTextView;
use ide_window_model::history::History;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSToolbarItemGroup;
use objc2_foundation::NSObject;

use crate::problems_view::ProblemsPanel;

/// The back and forward history of every window and the target of the toolbar's arrows.
#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) histories: RefCell<Vec<(WindowId, History)>>,
    pub(crate) navigator: OnceCell<Retained<NSObject>>,
    pub(crate) groups: RefCell<Vec<(Weak<NSToolbarItemGroup>, WindowId)>>,
}

impl Navigation {
    /// The files the user was in last in `window`, latest first and at most `limit`.
    pub(crate) fn recent_files(&self, window: WindowId, limit: usize) -> Vec<PathBuf> {
        (self.histories.borrow().iter())
            .find(|(owner, _)| *owner == window)
            .map_or_else(Vec::new, |(_, history)| history.recent_files(limit))
    }
}

/// The tasks offered and run, by window.
#[derive(Default)]
pub(crate) struct Tasks {
    pub(crate) target: OnceCell<Retained<NSObject>>,
    /// The tasks the palette offers, with the window it was opened over.
    pub(crate) offered: RefCell<Option<(u64, Vec<Task>)>>,
    /// The task each window ran last.
    pub(crate) last: RefCell<Vec<(u64, Task)>>,
}

/// The Problems panels of every window.
#[derive(Default)]
pub(crate) struct ProblemsPanels {
    pub(crate) panels: RefCell<Vec<(WindowId, Retained<ProblemsPanel>)>>,
    /// Whether the language servers tell the panels of what they publish.
    pub(crate) listening: Cell<bool>,
}

/// The servers of the open previews, one per folder.
#[derive(Default)]
pub(crate) struct SitePreviews {
    pub(crate) sites: RefCell<Vec<Site>>,
    /// Counts the changes, so that only the last of a burst reloads.
    pub(crate) changes: Cell<u64>,
    pub(crate) sweeping: Cell<bool>,
}

/// The rotors' delegates, which the rotors hold only weakly, until their editor is gone.
#[derive(Default)]
pub(crate) struct Rotors {
    pub(crate) delegates: RefCell<Vec<(Weak<EditorTextView>, Retained<NSObject>)>>,
}
