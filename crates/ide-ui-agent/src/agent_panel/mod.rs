//! The Agents panel of the sidebar: under its title, which offers a new session, one list of the folder's sessions, those
//! of AI tabs and of CLIs, with an archive behind the list's context menu (E68).

mod agents;
mod rows;
mod sessions;
mod store;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use ide_thread::ThreadIndex;
use objc2::rc::Retained;
#[cfg(feature = "selftest")]
use objc2_app_kit::NSView;
use objc2_app_kit::{NSAccessibility, NSLayoutAttribute, NSOutlineView, NSScrollView, NSStackView};
use splat_i18n::t;

use crate::Resume;
use ide_ui_common::panel::{ACCESSORY_INSET, HeldReload};
use ide_ui_common::ui_size;
use ide_ui_common::util::{main_after, main_soon, ns};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};
pub use rows::{small_label, spacer};
use sessions::Source;
pub use store::{PastSession, past_session, past_session_in_time, wait_for_writes};
pub(crate) use store::{
    agent_id_of, is_bookmarked_in, past_sessions_cached, read_past, record, remove, rename, set_archived,
    set_bookmarked, upsert,
};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// How far the panel's content keeps from the sidebar's leading edge: as far as the panel's title; at the trailing
/// edge it ends with the title's button.
const SIDE: f64 = 8.0;

/// The panel of one window.
pub(crate) struct AgentPanel {
    /// The panel's id among the open ones, which callbacks carry.
    id: usize,
    controller: Workspace,
    root: std::path::PathBuf,
    view: Retained<NSStackView>,
    sessions: Retained<NSOutlineView>,
    sessions_source: Retained<Source>,
    /// What the panel shows over its list while the folder has no session.
    empty: Retained<NSStackView>,
    show_archived: Cell<bool>,
    scheduled: Cell<bool>,
    /// The latest reading of the lists, so that an older one a worker answers late is dropped.
    reading: Cell<u64>,
    agents: agents::Agents,
    held: HeldReload,
    /// A reading waits, as the panel was out of view or its workspace off the screen.
    missed: Cell<bool>,
    panels: std::rc::Weak<crate::State>,
}

/// The agent panels of every window.
#[derive(Default)]
pub(crate) struct AgentPanels {
    panels: RefCell<Vec<Rc<AgentPanel>>>,
    last_id: Cell<usize>,
    offered_agents: agents::OfferedAgents,
    store: store::Store,
}

/// Reads the lists of every panel `state` holds again in the background.
fn reload_all(state: &crate::State) {
    let panels = state.agent_panels.panels.borrow().clone();
    for panel in panels {
        if panel.controller.is_open() {
            panel.reload_soon(state);
        }
    }
}

/// The panel of `controller`'s window among those `state` holds; the panels of closed windows are let go on the way.
fn panel_of(state: &crate::State, controller: &Workspace) -> Option<Rc<AgentPanel>> {
    let mut panels = state.agent_panels.panels.borrow_mut();
    panels.retain(|p| p.controller.is_open());
    panels.iter().find(|p| p.controller == *controller).cloned()
}

fn panel_by_key(state: &crate::State, key: usize) -> Option<Rc<AgentPanel>> {
    state.agent_panels.panels.borrow().iter().find(|p| p.id == key).cloned()
}

/// Lets go of the panel of `controller`'s window, which closes, among those `state` holds.
pub(crate) fn detach(state: &crate::State, controller: &Workspace) {
    (state.agent_panels.panels.borrow_mut()).retain(|p| p.controller.is_open() && p.controller != *controller);
}

/// Lets go of the Agents panel of the workspace, which is out of view, until [`attach`] builds it again.
pub fn release(state: &crate::State, controller: &(impl AsWorkspace + ?Sized)) {
    detach(state, &controller.as_workspace());
}

/// Puts the Agents panel of the workspace's base path in place of the app's Agents page
/// (`ViewsHost::show_agents_panel`).
pub fn attach(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    detach(&state, controller);
    let Some(root) = controller.project_root() else { return };
    let panel = AgentPanel::new(&state, controller, root);
    let accessory = panel.agents.new_session_button();
    crate::host::host().show_agents_panel(controller.id(), &panel.view, &accessory);
    state.agent_panels.panels.borrow_mut().push(panel.clone());
    store::read_bookmarks(&state);
    panel.reload_soon(&state);
}

/// Shows what changed in the sessions of `controller`'s window in its panel among those `state` holds, at most a few
/// times a second.
pub(crate) fn refresh(state: &crate::State, controller: &Workspace) {
    let Some(panel) = panel_of(state, controller) else {
        return;
    };
    if panel.misses() || panel.scheduled.replace(true) {
        return;
    }
    let key = panel.id;
    main_after(Duration::from_millis(400), move || {
        let state = crate::host::state();
        if let Some(panel) = panel_by_key(&state, key) {
            panel.scheduled.set(false);
            panel.reload_soon(&state);
        }
    });
}

fn bookmarks_file() -> std::path::PathBuf {
    ThreadIndex::default_dir().join("bookmarks.json")
}

fn bookmarks() -> BTreeSet<String> {
    bookmarks_in(&bookmarks_file())
}

fn bookmarks_in(file: &Path) -> BTreeSet<String> {
    ide_core::atomic_write::read_json(file)
        .unwrap_or_else(|error| {
            ide_core::diag::report("reading the bookmarks", error);
            None
        })
        .unwrap_or_default()
}

fn write_bookmarks(marks: &BTreeSet<String>) -> std::io::Result<()> {
    write_bookmarks_to(&bookmarks_file(), marks)
}

/// Writes `marks` as the bookmarks in `file`, unless `file` holds something it could not read as bookmarks.
fn write_bookmarks_to(file: &Path, marks: &BTreeSet<String>) -> std::io::Result<()> {
    ide_core::atomic_write::read_json::<BTreeSet<String>>(file)?;
    ide_core::atomic_write::write(file, &serde_json::to_vec(marks).unwrap_or_default())
}

/// The sessions of `cwd` that can be resumed, newest first: the index's, then — experimental — those the CLI saved
/// from a terminal, then the folder's Codex threads. Reads the disk; the main thread takes `past_sessions_cached`.
pub(crate) fn past_sessions(cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    ide_session::history::past_sessions(&environment(), cwd, limit)
}

/// The session `session` of `cwd` as `past_sessions` lists it, read without listing the others.
pub(crate) fn find_past_session(index: &ThreadIndex, cwd: &Path, session: &str) -> Option<Resume> {
    ide_session::history::find_past_session(index, &environment(), cwd, session)
}

/// The login shell's environment as far as it is known, which names the CLI's configuration folder.
fn environment() -> Vec<(String, String)> {
    ide_ui_common::workspace_host::environment(std::time::Duration::ZERO)
}

impl AgentPanel {
    /// The panel of `controller`'s window on the folder `root`, under an id `state` never gave out before.
    fn new(state: &Rc<crate::State>, controller: &Workspace, root: std::path::PathBuf) -> Rc<AgentPanel> {
        let mtm = controller.mtm();
        let agents = agents::Agents::new(controller, state);
        let (sessions, sessions_source) = sessions::outline(mtm);
        let empty = agents.empty_state();
        let view = NSStackView::new(mtm);
        view.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Vertical);
        view.setAlignment(NSLayoutAttribute::Leading);
        ui_size::keep(&*view, ui_size::Aspect::Insets, |view| {
            view.setEdgeInsets(objc2_foundation::NSEdgeInsets {
                top: 0.0,
                left: SIDE,
                bottom: ui_size::scaled(8.0),
                right: ACCESSORY_INSET,
            });
        });
        let ids = &state.agent_panels.last_id;
        ids.set(ids.get() + 1);
        let panel = Rc::new(AgentPanel {
            id: ids.get(),
            controller: *controller,
            root,
            view,
            sessions,
            sessions_source,
            empty,
            show_archived: Cell::new(false),
            scheduled: Cell::new(false),
            reading: Cell::new(0),
            agents,
            held: HeldReload::default(),
            missed: Cell::new(false),
            panels: Rc::downgrade(state),
        });
        let weak = Rc::downgrade(&panel);
        let came = move || {
            if let Some(panel) = weak.upgrade()
                && (panel.held.catch_up(&panel.sessions) || panel.missed.get())
                && let Some(state) = panel.panels.upgrade()
            {
                panel.reload_soon(&state);
            }
        };
        HeldReload::watch(&panel.view, came.clone());
        crate::in_view::watch_view(&panel.view, came, None);
        panel.sessions_source.set_panel(panel.id, state);
        let scroll = scroll(mtm, &panel.sessions);
        panel.view.addArrangedSubview(&scroll);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll
            .widthAnchor()
            .constraintEqualToAnchor_constant(&panel.view.widthAnchor(), -SIDE - ACCESSORY_INSET)
            .setActive(true);
        panel.sessions.setAccessibilityLabel(Some(&ns(t("Sitzungen"))));
        panel.place_empty_state(&scroll);
        panel
    }

    /// Lays the empty state over the list rather than in its place, so that the list's context menu still offers the
    /// archive.
    fn place_empty_state(&self, scroll: &NSScrollView) {
        let empty = &self.empty;
        empty.setHidden(true);
        self.view.addSubview(empty);
        empty.setTranslatesAutoresizingMaskIntoConstraints(false);
        let raised = empty
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&scroll.centerYAnchor(), -40.0);
        ui_size::follow_length(&raised, -40.0);
        raised.setActive(true);
        empty
            .centerXAnchor()
            .constraintEqualToAnchor(&scroll.centerXAnchor())
            .setActive(true);
        empty
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&scroll.widthAnchor())
            .setActive(true);
    }

    /// Reads the index and the open tabs `state` holds again and shows them.
    fn reload(&self, state: &crate::State) {
        self.reading.set(self.reading.get() + 1);
        self.show(state, Lists::read(&self.root, self.show_archived.get()));
    }

    /// `reload` with the files read on a worker thread, as the transcripts of a folder take long to read; the newest
    /// reading wins. A panel out of view reads once it comes into view.
    fn reload_soon(&self, state: &crate::State) {
        if self.misses() {
            return;
        }
        let reading = self.reading.get() + 1;
        self.reading.set(reading);
        let (key, root, archived) = (self.id, self.root.clone(), self.show_archived.get());
        let spawned = ide_ui_common::util::spawn("agent-panel", move || {
            let lists = Lists::read(&root, archived);
            main_soon(move || {
                let state = crate::host::state();
                if let Some(panel) = panel_by_key(&state, key)
                    && panel.reading.get() == reading
                {
                    panel.show(&state, lists);
                }
            });
        });
        if spawned.is_err() {
            self.reload(state);
        }
    }

    /// Whether a reading waits, because the panel is out of view; it then runs on coming back.
    fn misses(&self) -> bool {
        let away = crate::in_view::out_of_view(&self.sessions);
        self.missed.set(away);
        away
    }

    fn show(&self, state: &crate::State, lists: Lists) {
        let Some(controller) = self.controller.load() else {
            return;
        };
        if self.held.holds(&self.sessions) {
            return;
        }
        let tabs = state.tabs_of(&controller);
        let model = sessions::Model::build(&sessions::Inputs {
            index: &lists.index,
            root: &self.root,
            tabs: &tabs,
            archived: lists.archived,
            terminal: lists.terminal,
            codex: lists.codex,
            bookmarks: &lists.bookmarks,
        });
        self.empty.setHidden(lists.archived || !model.is_empty());
        self.sessions_source.show(&self.sessions, model);
    }

    fn controller(&self) -> Option<Workspace> {
        self.controller.load()
    }
}

/// What the panel lists besides the open tabs, as read from the disk.
struct Lists {
    index: ThreadIndex,
    archived: bool,
    terminal: Vec<ide_session::history::PastSession>,
    /// The Codex threads of the folder the running Codex last named.
    codex: Vec<(Resume, SystemTime)>,
    bookmarks: BTreeSet<String>,
}

impl Lists {
    fn read(root: &Path, archived: bool) -> Lists {
        Lists {
            index: ThreadIndex::open(&ThreadIndex::default_dir()),
            archived,
            terminal: if archived {
                Vec::new()
            } else {
                ide_session::history::cli_sessions(&environment(), root)
            },
            codex: if archived {
                Vec::new()
            } else {
                ide_session::history::codex_threads(root)
            },
            bookmarks: bookmarks(),
        }
    }
}

fn scroll(mtm: objc2::MainThreadMarker, outline: &NSOutlineView) -> Retained<NSScrollView> {
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(outline));
    scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_replace_the_file_whole_and_leave_no_scratch_file() {
        let dir = ide_core::testing::scratch("bookmarks");
        let file = dir.path().join("threads").join("bookmarks.json");
        let first: BTreeSet<String> = ["a".to_string(), "b".to_string()].into();
        write_bookmarks_to(&file, &first).unwrap();
        assert_eq!(bookmarks_in(&file), first);
        let second: BTreeSet<String> = ["c".to_string()].into();
        write_bookmarks_to(&file, &second).unwrap();
        assert_eq!(bookmarks_in(&file), second);
        let names: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["bookmarks.json"]);
    }

    #[test]
    fn bookmarks_that_do_not_parse_are_kept_and_never_written_over() {
        let dir = ide_core::testing::scratch("bookmarks-damaged");
        let file = dir.path().join("bookmarks.json");
        std::fs::write(&file, b"{\"newer\": true}").unwrap();
        assert!(bookmarks_in(&file).is_empty());
        let marks: BTreeSet<String> = ["a".to_string()].into();
        assert!(write_bookmarks_to(&file, &marks).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{\"newer\": true}");
        assert_eq!(
            std::fs::read(ide_core::atomic_write::bad_copy(&file)).unwrap(),
            b"{\"newer\": true}"
        );
    }
}
