//! What the windows show, written down while the app runs, and put back at launch together with the unsaved text a
//! crash left behind (E24). The record follows each change of windows or tabs a moment later, so a crash leaves the
//! latest one behind; the copies of unsaved text are `editor::recovery`'s. The record names each window's folder and
//! editors; the tabs of every kind are the folder's layout (E60), which a launch builds first and then fills with the
//! copies.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use ide_core::lane::InOrder;
use ide_core::settings::{Settings, State, keys, remembered};
use ide_document::recovery::{Pending, Recovery, RecoveryId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use crate::context::{AppContext, app};
use crate::util::main_after;
use crate::window::layout::Document;
use crate::window::{TabId, WindowController};

/// How long the record waits after a change, so that a burst of changes writes it once.
const SETTLE: Duration = Duration::from_secs(1);

mod later;
mod stored;

/// What a window shows, as the next launch puts it back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowRecord {
    pub(crate) project: Option<PathBuf>,
    pub(crate) tabs: Vec<TabRecord>,
    /// The tab in front, as an index into `tabs`.
    pub(crate) selected: Option<usize>,
    /// The group of workspaces the window was one of, by its place among the groups (E202).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) group: Option<usize>,
    /// The name the user gave the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    /// Whether it was the workspace of its group that showed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) shown: bool,
    /// The machine of a remote workspace, whose read-only copy on this Mac `project` is (E207).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) remote: Option<ide_remote::Target>,
}

/// A tab that comes back at the next launch: the welcome tab, or an editor with its file, if it has one, and the name
/// of its copy against a crash, which exists while its text is unsaved.
pub(crate) use ide_restore::SavedDocument as TabRecord;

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
            || (record.project.as_deref()).is_none_or(|folder| !crate::server_workspaces::left_out(cx, folder))
    });
    let reopen = settings.get(&keys::REOPEN_PROJECTS);
    // Each remote workspace's machine comes back first, which makes its folder here and is held by its window.
    let remotes = reconnect(cx, &mut records, reopen);
    let windows = plan(records, &pending, reopen, Path::is_dir);
    let mut restore = Restore {
        reopen,
        recovery,
        copies: pending.into_iter().map(|p| (p.id.as_str().to_string(), p)).collect(),
        font_size: settings.get(&keys::FONT_SIZE),
        files: Vec::new(),
    };
    // Workspaces that did not show come back off screen, in their groups, while workspaces are on (E202).
    let grouping = crate::window::workspaces::enabled();
    let fronts = if grouping {
        later::fronts(&windows)
    } else {
        HashSet::new()
    };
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
    copies: HashMap<String, Pending>,
    font_size: f64,
    /// The copies of documents with a file, whose files are looked at once the windows show.
    files: Vec<RecoveryId>,
}

impl Restore {
    /// Opens the window of `record`: the folder's tabs, an editor's copy in place of its file, then the
    /// record's other editors and copies, such as untitled ones, in tabs of their own.
    /// A workspace off screen, `hidden`, opens without showing. The window.
    fn window(
        &mut self,
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        record: &WindowRecord,
        hidden: bool,
    ) -> Retained<WindowController> {
        let shown = record.project.as_deref().and_then(|root| {
            cx.windows()
                .find(|w| w.folder().project_root().as_deref() == Some(root))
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
        controller
            .restoring()
            .restore_editor_tabs(|| self.tabs(&controller, record, layout));
        controller
    }

    fn tabs(&mut self, controller: &WindowController, record: &WindowRecord, layout: bool) {
        controller.clear_tabs();
        let mut restored = 0;
        if layout {
            let copied = self.copied();
            controller.restore_layout_with(
                &mut |controller, document| self.document(controller, document, &mut restored),
                &|tab| copied.holds(tab),
            );
        }
        let front = controller.selected_tab();
        let mut opened = Vec::with_capacity(record.tabs.len());
        for tab in &record.tabs {
            let id = match tab {
                TabRecord::Welcome if controller.restoring().restores_welcome_later() => None,
                TabRecord::Welcome => Some(controller.open_welcome()),
                TabRecord::Editor { path, recovery } => {
                    let open = path
                        .as_deref()
                        .and_then(|path| controller.tab_with_key(&path.to_string_lossy()));
                    match (open, self.copies.remove(recovery)) {
                        (Some(id), _) => Some(id),
                        (None, Some(copy)) if self.recovered(controller, &copy) => {
                            restored += 1;
                            controller.selected_tab()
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
        if controller.tab_ids().is_empty() {
            controller.open_welcome();
        }
        // The record names the tab in front only when it is an editor or a welcome page; else the layout does.
        let selected = record.selected.and_then(|index| opened.get(index).copied().flatten());
        if let Some(id) = selected.or(front) {
            controller.select_tab_by_id(id);
        }
        if restored > 0 {
            controller.show_notice(&restored_text(restored));
        }
    }

    /// The documents the copies are of, whose tabs of the layout open at once, as only `document` puts a copy in.
    fn copied(&self) -> Copied {
        Copied {
            paths: self.copies.values().filter_map(|copy| copy.path.clone()).collect(),
            names: self.copies.keys().cloned().collect(),
        }
    }

    /// Opens the tab of an editor of the folder's layout, from the copy a crash left of its text if there is one;
    /// an untitled document comes back only from its copy. Whether it opened.
    fn document(&mut self, controller: &WindowController, document: Document, restored: &mut usize) -> bool {
        let name = match document {
            Document::Untitled(name) => Some(name.to_string()),
            Document::File(path) => self
                .copies
                .iter()
                .find(|(_, copy)| copy.path.as_deref() == Some(path))
                .map(|(name, _)| name.clone()),
        };
        if let Some(copy) = name.and_then(|name| self.copies.remove(&name))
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
    fn recovered(&mut self, controller: &WindowController, copy: &Pending) -> bool {
        match self.recovery.restore(&copy.id) {
            Ok(recovered) => {
                if recovered.pending.path.is_some() {
                    self.files.push(copy.id.clone());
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

/// The files and untitled documents a crash left copies of.
struct Copied {
    paths: HashSet<PathBuf>,
    names: HashSet<String>,
}

impl Copied {
    /// Whether the window tab `tab` shows one of them.
    fn holds(&self, tab: &ide_layout::WindowTab) -> bool {
        tab.documents().into_iter().any(|document| {
            document
                .read::<ide_layout::Editor>()
                .is_some_and(|editor| self.paths.contains(&editor.path))
                || document
                    .read::<ide_layout::Untitled>()
                    .is_some_and(|untitled| self.names.contains(&untitled.recovery))
        })
    }
}

fn restored_text(count: usize) -> String {
    if count == 1 {
        t("Ein Dokument wiederhergestellt").to_string()
    } else {
        tf("{} Dokumente wiederhergestellt", &[&count.to_string()])
    }
}

/// The windows to open at launch, from the windows of the last run and the copies a crash left: every recorded window
/// if `reopen`, else only the tabs that hold a copy. A copy no record names joins the window of its folder, or one of
/// its own. A window whose folder is gone keeps only its copies, and a window without a folder comes back only with
/// editor tabs.
fn plan(
    records: Vec<WindowRecord>,
    copies: &[Pending],
    reopen: bool,
    is_folder: impl Fn(&Path) -> bool,
) -> Vec<WindowRecord> {
    let copy_names: HashSet<&str> = copies.iter().map(|copy| copy.id.as_str()).collect();
    let mut named: HashSet<String> = HashSet::new();
    let mut windows = Vec::new();
    for mut record in records {
        let gone = record.project.as_deref().is_some_and(|project| !is_folder(project));
        retain_tabs(&mut record, |tab| match tab {
            TabRecord::Editor { recovery, .. } if copy_names.contains(recovery.as_str()) => {
                named.insert(recovery.clone())
            }
            _ => reopen && !gone,
        });
        if gone {
            record.project = None;
            record.group = None;
        }
        let editors = record.tabs.iter().any(|tab| matches!(tab, TabRecord::Editor { .. }));
        let copied = record
            .tabs
            .iter()
            .any(|tab| matches!(tab, TabRecord::Editor { recovery, .. } if copy_names.contains(recovery.as_str())));
        let keep = if reopen {
            record.project.is_some() || editors
        } else {
            copied
        };
        if keep {
            windows.push(record);
        }
    }
    for copy in copies.iter().filter(|copy| !named.contains(copy.id.as_str())) {
        let tab = TabRecord::Editor {
            path: copy.path.clone(),
            recovery: copy.id.as_str().to_string(),
        };
        let project = copy.project.clone().filter(|project| is_folder(project));
        match windows.iter_mut().find(|window| window.project == project) {
            Some(window) => window.tabs.push(tab),
            None => windows.push(WindowRecord {
                project,
                tabs: vec![tab],
                ..WindowRecord::default()
            }),
        }
    }
    windows
}

/// Keeps the tabs `keep` says yes to, in order, with the selection on the same tab or on none.
fn retain_tabs(record: &mut WindowRecord, mut keep: impl FnMut(&TabRecord) -> bool) {
    let selected = record.selected.take();
    let mut kept = Vec::with_capacity(record.tabs.len());
    for (index, tab) in std::mem::take(&mut record.tabs).into_iter().enumerate() {
        if keep(&tab) {
            if selected == Some(index) {
                record.selected = Some(kept.len());
            }
            kept.push(tab);
        }
    }
    record.tabs = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(name: &str, path: Option<&str>, project: Option<&str>) -> Pending {
        Pending {
            id: RecoveryId::parse(name).unwrap(),
            path: path.map(PathBuf::from),
            title: None,
            project: project.map(PathBuf::from),
            saved: std::time::UNIX_EPOCH,
        }
    }

    fn editor(path: Option<&str>, recovery: &str) -> TabRecord {
        TabRecord::Editor {
            path: path.map(PathBuf::from),
            recovery: recovery.into(),
        }
    }

    fn window(project: Option<&str>, tabs: Vec<TabRecord>, selected: Option<usize>) -> WindowRecord {
        WindowRecord {
            project: project.map(PathBuf::from),
            tabs,
            selected,
            ..WindowRecord::default()
        }
    }

    fn folders(path: &Path) -> bool {
        path.starts_with("/p")
    }

    #[test]
    fn the_last_run_comes_back_as_it_was_with_the_copies_in_their_tabs() {
        let records = vec![
            window(
                Some("/p/a"),
                vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1"), editor(None, "b2")],
                Some(1),
            ),
            window(Some("/p/b"), vec![], None),
        ];
        let copies = [copy("b2", None, Some("/p/a"))];
        assert_eq!(plan(records.clone(), &copies, true, folders), records);
    }

    #[test]
    fn without_reopening_only_the_tabs_with_a_copy_come_back() {
        let records = vec![
            window(
                Some("/p/a"),
                vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1"), editor(None, "b2")],
                Some(2),
            ),
            window(Some("/p/b"), vec![editor(Some("/p/b/y.rs"), "c3")], Some(0)),
        ];
        let copies = [copy("b2", None, Some("/p/a"))];
        assert_eq!(
            plan(records, &copies, false, folders),
            [window(Some("/p/a"), vec![editor(None, "b2")], Some(0))]
        );
    }

    #[test]
    fn a_copy_no_window_names_joins_its_folder_or_a_window_of_its_own() {
        let records = vec![window(Some("/p/a"), vec![TabRecord::Welcome], Some(0))];
        let copies = [
            copy("a1", Some("/p/a/x.rs"), Some("/p/a")),
            copy("b2", None, None),
            copy("c3", Some("/elsewhere/z.txt"), Some("/gone")),
        ];
        assert_eq!(
            plan(records, &copies, true, folders),
            [
                window(
                    Some("/p/a"),
                    vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1")],
                    Some(0)
                ),
                window(
                    None,
                    vec![editor(None, "b2"), editor(Some("/elsewhere/z.txt"), "c3")],
                    None
                ),
            ]
        );
    }

    #[test]
    fn a_window_whose_folder_is_gone_keeps_only_its_copies_and_a_copy_comes_back_once() {
        let records = vec![
            window(
                Some("/gone"),
                vec![TabRecord::Welcome, editor(Some("/gone/x"), "a1")],
                Some(0),
            ),
            window(Some("/gone/too"), vec![editor(Some("/gone/too/y"), "b2")], Some(0)),
            window(Some("/p/a"), vec![editor(Some("/gone/x"), "a1")], Some(0)),
            window(None, vec![TabRecord::Welcome], Some(0)),
        ];
        let copies = [copy("a1", Some("/gone/x"), Some("/gone"))];
        assert_eq!(
            plan(records, &copies, true, folders),
            [
                window(None, vec![editor(Some("/gone/x"), "a1")], None),
                window(Some("/p/a"), vec![], None),
            ]
        );
    }

    #[test]
    fn a_record_reads_back_as_written() {
        let records = vec![window(
            Some("/p/a"),
            vec![TabRecord::Welcome, editor(Some("/p/a/x.rs"), "a1"), editor(None, "b2")],
            Some(2),
        )];
        let json = serde_json::to_value(&records).unwrap();
        assert_eq!(json[0]["tabs"][1]["kind"], "editor");
        assert_eq!(serde_json::from_value::<Vec<WindowRecord>>(json).unwrap(), records);
    }

    #[test]
    fn a_workspace_keeps_its_group_name_and_place_and_an_old_record_reads_without_them() {
        let record = WindowRecord {
            project: Some(PathBuf::from("/p/a")),
            group: Some(1),
            name: Some("Kunde".into()),
            shown: true,
            ..WindowRecord::default()
        };
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<WindowRecord>(&text).unwrap(), record);
        let old: WindowRecord = serde_json::from_str(r#"{"project":"/p/a","tabs":[],"selected":null}"#).unwrap();
        assert_eq!(old, window(Some("/p/a"), vec![], None));
    }

    #[test]
    fn a_workspace_whose_folder_is_gone_leaves_its_group() {
        let record = WindowRecord {
            project: Some(PathBuf::from("/gone")),
            tabs: vec![editor(Some("/gone/a.rs"), "c1")],
            group: Some(0),
            ..WindowRecord::default()
        };
        let copies = [copy("c1", Some("/gone/a.rs"), Some("/gone"))];
        let planned = plan(vec![record], &copies, true, folders);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].group, None);
    }

    #[test]
    fn the_note_counts_what_came_back() {
        assert_eq!(restored_text(1), t("Ein Dokument wiederhergestellt"));
        assert_eq!(restored_text(3), tf("{} Dokumente wiederhergestellt", &["3"]));
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
