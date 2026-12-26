//! What the windows show, written down while the app runs, and put back at launch together with the unsaved text a
//! crash left behind (E24). The record follows each change of windows or tabs a moment later, so a crash leaves the
//! latest one behind; the copies of unsaved text are `editor::recovery`'s. The record names each window's folder and
//! editors; the tabs of every kind are the folder's layout (E60), which a launch builds first and then fills with the
//! copies.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::settings::{Settings, State, keys, remembered};
use ide_document::recovery::{Pending, Recovery, RecoveryId};
use ide_window_model::restore::{Copied, fronts, plan};
use ide_window_model::stored;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use splat_i18n::{t, tf};

use crate::util::main_on_run_loop;
use crate::window::AppContext;
use crate::window::layout::{Document, Meanwhile, Opened};
use crate::window::{TabId, WindowController};
use ide_window_model::launch::{Comes, Returning, comes};

pub(crate) use ide_window_model::record::{TabRecord, WindowRecord};

mod damaged;
mod later;

/// The app quits: what it wrote down last stays, as the terminals and agents that end now change their tabs.
pub(crate) fn quitting(cx: &AppContext) {
    cx.session().quitting.set(true);
}

/// Opens the windows of the last run with their tabs if the user wants them back, and in any case every document a
/// crash left unsaved, each window with a note of how many came back; how many windows opened.
pub(crate) fn restore(cx: &Rc<AppContext>, mtm: MainThreadMarker) -> usize {
    let recovery = Recovery::in_data_dir();
    let damaged = set_aside_damaged(&recovery);
    let pending = recovery.pending().unwrap_or_else(|error| {
        crate::diag::report("reading the recovery copies", error);
        Vec::new()
    });
    let settings = Settings::load_user();
    let mut state = State::load_user();
    let mut records = stored::load(&mut state);
    if records.is_empty() {
        records = state
            .get(&remembered::OPEN_PROJECTS)
            .into_iter()
            .map(|project| WindowRecord {
                project: Some(project),
                ..WindowRecord::default()
            })
            .collect();
    }
    records.retain(|record| {
        record.remote.is_some()
            || (record.project.as_deref()).is_none_or(|folder| !cx.server_workspaces().leaves_out(folder))
    });
    let reopen = settings.get(&ide_ui_settings::keys::REOPEN_PROJECTS);
    // Each remote workspace's machine comes back first, which makes its folder here and is held by its window.
    let remotes = reconnect(cx, &mut records, reopen);
    let windows = plan(records, &pending, reopen, |folder| {
        !ide_ui_common::disk::folder_gone(folder)
    });
    let restore = Rc::new(Restore {
        reopen,
        recovery,
        copies: RefCell::new(pending.into_iter().map(|p| (p.id.as_str().to_string(), p)).collect()),
        font_size: settings.get(&keys::FONT_SIZE),
        files: RefCell::default(),
        opened: Cell::new(false),
        damaged: Cell::new(damaged),
    });
    // Workspaces that did not show come back off screen, in their groups, while workspaces are on.
    let grouping = crate::window::workspaces::enabled();
    let fronts = if grouping { fronts(&windows) } else { HashSet::new() };
    let mut members = Vec::new();
    let mut waiting = Returning::default();
    for (index, window) in windows.iter().enumerate() {
        let Some(group) = window.group.filter(|_| grouping) else {
            let controller = restore.window(cx, mtm, window, false);
            if let Some(name) = &window.name {
                crate::window::workspaces::restore_name(&controller, name);
            }
            continue;
        };
        if !fronts.contains(&index) {
            waiting.wait(index);
            continue;
        }
        let controller = restore.window(cx, mtm, window, false);
        waiting.front(group, index, controller.clone(), window.name.clone());
        members.push(crate::window::workspaces::Restored {
            group,
            shown: window.shown,
            name: window.name.clone(),
            controller,
        });
    }
    crate::window::workspaces::put_back(cx, members);
    let count = windows.len();
    let later = later::Later {
        cx: Rc::clone(cx),
        restore,
        windows,
        waiting,
        remotes,
    };
    later::start(later, mtm);
    count
}

/// The local workspaces of the record, in its order, with the names the user gave them.
pub(crate) fn recorded_workspaces() -> Vec<(PathBuf, Option<String>)> {
    let mut state = State::load_user();
    (stored::load(&mut state).into_iter())
        .filter(|record| record.remote.is_none())
        .filter_map(|record| Some((record.project?, record.name)))
        .collect()
}

/// The machines of the remote workspaces of `records`, connecting, if the windows come back; else the records forget
/// them, as their folders here hold nothing to keep.
fn reconnect(cx: &AppContext, records: &mut [WindowRecord], reopen: bool) -> Vec<Rc<ide_ui_remote::Remote>> {
    let mut remotes = Vec::new();
    for record in records.iter_mut() {
        let (Some(target), Some(base)) = (record.remote.take(), record.project.clone()) else {
            continue;
        };
        if !reopen {
            record.project = None;
            continue;
        }
        let remote = cx.remotes().at(target, base);
        remote.connect();
        record.remote = Some(remote.target());
        remotes.push(remote);
    }
    remotes
}

/// Puts the copies that cannot be read out of the way; how many there were.
fn set_aside_damaged(recovery: &Recovery) -> usize {
    let damaged = recovery.damaged().unwrap_or_else(|error| {
        crate::diag::report("looking for damaged recovery copies", error);
        Vec::new()
    });
    for id in &damaged {
        crate::diag::report("a damaged recovery copy was set aside", id.as_str());
        if let Err(error) = recovery.set_aside(id) {
            crate::diag::report("setting aside a recovery copy", error);
        }
    }
    damaged.len()
}

/// What a launch puts back while it opens the windows.
struct Restore {
    /// Whether the windows come back with their tabs, or only with the copies.
    reopen: bool,
    recovery: Recovery,
    /// The copies not yet in a tab, by name.
    copies: RefCell<HashMap<String, Pending>>,
    font_size: f64,
    /// The copies of documents with a file, whose files are looked at once the windows show.
    files: RefCell<Vec<RecoveryId>>,
    /// Whether every window is open, after which only tabs whose folder is read late still come back.
    opened: Cell<bool>,
    /// How many copies could not be read since the user was last told.
    damaged: Cell<usize>,
}

impl Restore {
    /// Opens the window of `record`: the folder's tabs, an editor's copy in place of its file, then the
    /// record's other editors and copies, such as untitled ones, in tabs of their own.
    /// A workspace off screen, `hidden`, opens without showing. The window, whose tabs come once its folder is read.
    fn window(
        self: &Rc<Self>,
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        record: &WindowRecord,
        hidden: bool,
    ) -> Retained<WindowController> {
        let shown = record.project.as_deref().and_then(|root| {
            cx.windows().find(|w| {
                let shown = w.folder().project_root().or_else(|| w.folder().project());
                shown.as_deref() == Some(root)
            })
        });
        let controller = shown.unwrap_or_else(|| {
            if hidden {
                WindowController::open_hidden(cx, mtm, record.project.clone())
            } else {
                WindowController::open_new(cx, mtm, record.project.clone())
            }
        });
        let layout = self.reopen && record.project.is_some();
        if record.tabs.is_empty() && !layout {
            return controller;
        }
        if controller.folder().is_loading() {
            controller.restoring().expect(Some(record.clone()));
        }
        let (restore, record) = (Rc::clone(self), record.clone());
        let meanwhile = Meanwhile::from_now(&controller);
        controller.folder().when_ready(move |controller| {
            controller.restoring().expect(None);
            meanwhile.put_back(controller, |opened| restore.tabs(controller, &record, layout, opened));
            if restore.opened.get() {
                restore.follow_up(controller.context());
            }
        });
        controller
    }

    /// Every window is open.
    fn all_opened(&self, cx: &AppContext) {
        self.opened.set(true);
        self.follow_up(cx);
    }

    /// Looks at the files of the documents that came back from copies, and tells of the copies that did not.
    fn follow_up(&self, cx: &AppContext) {
        damaged::tell(cx, &self.recovery, self.damaged.take());
        let files = self.files.take();
        if !files.is_empty() {
            let editors = cx.editor().way();
            main_on_run_loop(move || {
                editors.with(|cx| crate::editor::check_recovered(cx, &files));
            });
        }
    }

    fn tabs(&self, controller: &WindowController, record: &WindowRecord, layout: bool, meanwhile: &Opened) {
        if meanwhile.is_empty() {
            controller.tabs().clear();
        }
        let mut restored = 0;
        if layout {
            let copied = Copied::of(self.copies.borrow().values());
            crate::window::layout::restore(
                controller,
                &mut |controller, document| match document {
                    Document::File(path) if meanwhile.shows(controller, path) => false,
                    _ => self.document(controller, document, &mut restored),
                },
                &|tab| copied.holds(tab),
            );
        }
        let front = controller.tabs().selected();
        let mut opened = Vec::with_capacity(record.tabs.len());
        for tab in &record.tabs {
            let id = match tab {
                TabRecord::Welcome if controller.restoring().restores_welcome_later() => None,
                TabRecord::Welcome => Some(crate::window::open_welcome(controller)),
                TabRecord::Editor { path, recovery } => {
                    let open = path
                        .as_deref()
                        .and_then(|path| controller.tabs().with_key(&path.to_string_lossy()));
                    let copy = self.copies.borrow_mut().remove(recovery);
                    let recovered = || {
                        let came = copy.is_some_and(|copy| self.recovered(controller, &copy));
                        restored += usize::from(came);
                        came
                    };
                    let later = || {
                        path.as_deref()
                            .is_some_and(|path| controller.restoring().restores_later(path))
                    };
                    match comes(open.is_some(), recovered, later) {
                        Comes::Open => open,
                        Comes::Copy => controller.tabs().selected(),
                        Comes::Later => None,
                        Comes::File => self.reopen(controller, path.as_deref()),
                    }
                }
            };
            opened.push(id);
        }
        if controller.tabs().ids().is_empty() {
            crate::window::open_welcome(controller);
        }
        // The record names the tab in front only when it is an editor or a welcome page; else the layout does.
        let selected = record.selected.and_then(|index| opened.get(index).copied().flatten());
        if let Some(id) = selected.or(front) {
            controller.tabs().select(id);
        }
        if restored > 0 {
            controller.show_notice(&restored_text(restored));
        }
    }

    /// Opens the tab of an editor of the folder's layout, from the copy a crash left of its text if there is one;
    /// an untitled document comes back only from its copy. Whether it opened.
    fn document(&self, controller: &WindowController, document: Document, restored: &mut usize) -> bool {
        let name = match document {
            Document::Untitled(name) => Some(name.to_string()),
            Document::File(path) => self
                .copies
                .borrow()
                .iter()
                .find(|(_, copy)| copy.path.as_deref() == Some(path))
                .map(|(name, _)| name.clone()),
        };
        if let Some(copy) = name.and_then(|name| self.copies.borrow_mut().remove(&name))
            && self.recovered(controller, &copy)
        {
            *restored += 1;
            return true;
        }
        match document {
            Document::File(path) => self.reopen(controller, Some(path)).is_some(),
            Document::Untitled(_) => false,
        }
    }

    /// Opens the document of `copy`; a copy that cannot be read is set aside and its file, if any, opens as it is.
    fn recovered(&self, controller: &WindowController, copy: &Pending) -> bool {
        match self.recovery.restore(&copy.id) {
            Ok(recovered) => {
                if recovered.pending.path.is_some() {
                    self.files.borrow_mut().push(copy.id.clone());
                }
                crate::editor::open_recovered(controller.context().editor(), controller, recovered, self.font_size);
                true
            }
            Err(error) => {
                crate::diag::report("reading a recovery copy", error);
                self.damaged.set(self.damaged.get() + 1);
                if let Err(error) = self.recovery.set_aside(&copy.id) {
                    crate::diag::report("setting aside a recovery copy", error);
                }
                false
            }
        }
    }

    fn reopen(&self, controller: &WindowController, path: Option<&Path>) -> Option<TabId> {
        controller.restoring().restore_editor(path?, self.font_size)
    }
}

fn restored_text(count: usize) -> String {
    if count == 1 {
        t("Ein Dokument wiederhergestellt").to_string()
    } else {
        tf("{} Dokumente wiederhergestellt", &[&count.to_string()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_counts_what_came_back() {
        assert_eq!(restored_text(1), t("Ein Dokument wiederhergestellt"));
        assert_eq!(restored_text(3), tf("{} Dokumente wiederhergestellt", &["3"]));
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
