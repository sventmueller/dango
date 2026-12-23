//! What the windows show, written down while the app runs, and put back at launch together with the unsaved text a
//! crash left behind (E24). The record follows each change of windows or tabs a moment later, so a crash leaves the
//! latest one behind; the copies of unsaved text are `editor::recovery`'s. The record names each window's folder and
//! editors; the tabs of every kind are the folder's layout (E60), which a launch builds first and then fills with the
//! copies.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use ide_core::lane::InOrder;
use ide_core::settings::{Settings, State, keys, remembered};
use ide_document::recovery::{Pending, Recovery, RecoveryId};
use ide_window_model::restore::{Copied, fronts, plan};
use ide_window_model::stored;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use splat_i18n::{t, tf};

use crate::context::{AppContext, app};
use crate::util::{main_after, main_on_run_loop};
use crate::window::layout::{Document, Meanwhile, Opened};
use crate::window::{TabId, WindowController};

pub(crate) use ide_window_model::record::{TabRecord, WindowRecord};

/// How long the record waits after a change, so that a burst of changes writes it once.
const SETTLE: Duration = Duration::from_secs(1);

mod later;

/// Where writing down the record stands.
pub(crate) struct Saving {
    write_pending: Cell<bool>,
    quitting: Cell<bool>,
    /// Whether a launch is still putting workspaces back, before which the record of the last run stays.
    restoring: Cell<bool>,
    writes: InOrder,
}

impl Default for Saving {
    fn default() -> Saving {
        Saving {
            write_pending: Cell::default(),
            quitting: Cell::default(),
            restoring: Cell::default(),
            writes: InOrder::new(&ide_core::lane::UPKEEP),
        }
    }
}

/// The app quits: what it wrote down last stays, as the terminals and agents that end now change their tabs.
pub(crate) fn quitting(cx: &AppContext) {
    cx.session().quitting.set(true);
}

/// Whether the app quits, after it wrote down what the next launch puts back.
pub(crate) fn is_quitting(cx: &AppContext) -> bool {
    cx.session().quitting.get()
}

/// The windows or their tabs changed; the record follows a moment later.
pub(crate) fn changed() {
    let cx = app();
    if cx.session().quitting.get() {
        return;
    }
    ide_ui_companion::changed();
    if cx.session().write_pending.replace(true) {
        return;
    }
    main_after(SETTLE, || {
        let cx = app();
        cx.session().write_pending.set(false);
        remember(&cx);
    });
}

/// Writes down what the windows show now, and each folder's panels.
pub(crate) fn remember(cx: &AppContext) {
    if cx.session().quitting.get() || cx.session().restoring.get() {
        return;
    }
    crate::window::save_layouts(cx);
    let windows = crate::window::records(cx);
    cx.session()
        .write_soon("remembering the windows", move || stored::write(&windows));
}

impl Saving {
    /// Whether the app quits, after which nothing more is written down.
    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting.get()
    }

    fn set_restoring(&self, restoring: bool) {
        self.restoring.set(restoring);
    }

    /// Runs `write` on the upkeep lane after the writes given before it, later when the lane is full and never here;
    /// a failure is reported as `what`. A quit waits for [`Saving::all_written`].
    pub(crate) fn write_soon(&self, what: &'static str, write: impl FnOnce() -> std::io::Result<()> + Send + 'static) {
        self.writes.run(move || written(what, ide_core::lane::contained(write)));
    }

    /// Answers once every write given so far is done.
    pub(crate) fn all_written(&self) -> mpsc::Receiver<()> {
        let (done, written) = mpsc::channel();
        self.writes.run(move || {
            let _ = done.send(());
        });
        written
    }
}

fn written(what: &str, result: Option<std::io::Result<()>>) {
    match result {
        Some(Ok(())) => {}
        Some(Err(error)) => ide_core::diag::report(what, error),
        None => ide_core::diag::report(what, "the write panicked"),
    }
}

/// Opens the windows of the last run with their tabs if the user wants them back, and in any case every document a
/// crash left unsaved, each window with a note of how many came back; how many windows opened.
pub(crate) fn restore(cx: &Rc<AppContext>, mtm: MainThreadMarker) -> usize {
    let recovery = Recovery::in_data_dir();
    set_aside_damaged(&recovery);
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
    });
    // Workspaces that did not show come back off screen, in their groups, while workspaces are on (E202).
    let grouping = crate::window::workspaces::enabled();
    let fronts = if grouping { fronts(&windows) } else { HashSet::new() };
    let mut members = Vec::new();
    let mut waiting = later::Waiting::default();
    for (index, window) in windows.iter().enumerate() {
        let Some(group) = window.group.filter(|_| grouping) else {
            restore.window(cx, mtm, window, false);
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

fn set_aside_damaged(recovery: &Recovery) {
    let damaged = recovery.damaged().unwrap_or_else(|error| {
        crate::diag::report("looking for damaged recovery copies", error);
        Vec::new()
    });
    for id in damaged {
        crate::diag::report("a damaged recovery copy was set aside", id.as_str());
        if let Err(error) = recovery.set_aside(&id) {
            crate::diag::report("setting aside a recovery copy", error);
        }
    }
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
                restore.check_files();
            }
        });
        controller
    }

    /// Every window is open: the files of the documents that came back from copies are looked at.
    fn all_opened(&self) {
        self.opened.set(true);
        self.check_files();
    }

    fn check_files(&self) {
        let files = self.files.take();
        if !files.is_empty() {
            main_on_run_loop(move || crate::editor::check_recovered(&files));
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
                    match (open, copy) {
                        (Some(id), _) => Some(id),
                        (None, Some(copy)) if self.recovered(controller, &copy) => {
                            restored += 1;
                            controller.tabs().selected()
                        }
                        _ if path
                            .as_deref()
                            .is_some_and(|path| controller.restoring().restores_later(path)) =>
                        {
                            None
                        }
                        _ => self.reopen(controller, path.as_deref()),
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
                crate::editor::open_recovered(controller, recovered, self.font_size);
                true
            }
            Err(error) => {
                crate::diag::report("reading a recovery copy", error);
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
