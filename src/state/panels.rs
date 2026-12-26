//! What the parts of the windows keep across windows: the places the user went to, the tasks they ran, the problems
//! panels, the page previews and the rotors of the breakpoints.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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
    /// The task run last in each window, with the folder it ran in.
    pub(crate) last: RefCell<Vec<LastTask>>,
}

pub(crate) struct LastTask {
    window: u64,
    root: PathBuf,
    task: Task,
}

impl Tasks {
    /// The task run last in `window`, while that shows the folder `root` the task ran in.
    pub(crate) fn last_in(&self, window: u64, root: &Path) -> Option<Task> {
        (self.last.borrow().iter())
            .find(|last| last.window == window && last.root == root)
            .map(|last| last.task.clone())
    }

    /// `task` runs in `root`, the folder of `window`.
    pub(crate) fn ran(&self, window: u64, root: &Path, task: Task) {
        let mut last = self.last.borrow_mut();
        last.retain(|last| last.window != window);
        last.push(LastTask {
            window,
            root: root.to_path_buf(),
            task,
        });
    }
}

#[derive(Default)]
pub(crate) struct ProblemsPanels {
    pub(crate) panels: RefCell<Vec<(WindowId, Retained<ProblemsPanel>)>>,
    /// Whether the language servers tell the panels of what they publish.
    pub(crate) listening: Cell<bool>,
}

/// The origins whose files changed, until the files rest.
#[derive(Default)]
pub(crate) struct Changed {
    /// Counts the changes, so that only the last of a burst reloads.
    count: Cell<u64>,
    origins: RefCell<BTreeSet<String>>,
}

impl Changed {
    /// Notes a change below `origins`; its number, for [`Changed::rested`] after the pause.
    pub(crate) fn note(&self, origins: impl IntoIterator<Item = String>) -> u64 {
        self.origins.borrow_mut().extend(origins);
        self.count.set(self.count.get() + 1);
        self.count.get()
    }

    /// The origins to reload where nothing changed since change `number`, else none.
    pub(crate) fn rested(&self, number: u64) -> BTreeSet<String> {
        match self.count.get() == number {
            true => self.origins.take(),
            false => BTreeSet::new(),
        }
    }
}

/// The servers of the open previews, one per folder.
#[derive(Default)]
pub(crate) struct SitePreviews {
    pub(crate) sites: RefCell<Vec<Site>>,
    pub(crate) changed: Changed,
    pub(crate) sweeping: Cell<bool>,
}

/// The rotors' delegates, which the rotors hold only weakly, until their editor is gone.
#[derive(Default)]
pub(crate) struct Rotors {
    pub(crate) delegates: RefCell<Vec<(Weak<EditorTextView>, Retained<NSObject>)>>,
}

#[cfg(test)]
mod tests {
    use ide_project::tasks::{Kind, Origin};

    use super::*;

    #[test]
    fn the_last_task_repeats_only_in_the_folder_it_ran_in() {
        let tasks = Tasks::default();
        let deploy = Task {
            label: "deploy".into(),
            kind: Kind::Shell,
            command: "make deploy".into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            sets_up_worktrees: false,
            origin: Origin::Project,
        };
        tasks.ran(1, Path::new("/a"), deploy.clone());
        assert_eq!(tasks.last_in(1, Path::new("/a")), Some(deploy.clone()));
        assert_eq!(
            tasks.last_in(1, Path::new("/b")),
            None,
            "the window shows another folder"
        );
        assert_eq!(tasks.last_in(2, Path::new("/a")), None, "another window");
        tasks.ran(
            1,
            Path::new("/b"),
            Task {
                label: "b".into(),
                ..deploy
            },
        );
        assert_eq!(
            tasks.last_in(1, Path::new("/b")).map(|task| task.label).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn changes_below_two_previews_reload_both_once_the_files_rest() {
        let changed = Changed::default();
        let first = changed.note(["http://a".to_owned()]);
        let second = changed.note(["http://b".to_owned()]);
        assert!(changed.rested(first).is_empty(), "the files still change");
        assert_eq!(
            changed.rested(second).into_iter().collect::<Vec<_>>(),
            ["http://a", "http://b"]
        );
        let third = changed.note(["http://b".to_owned()]);
        assert_eq!(changed.rested(third).len(), 1);
    }
}
