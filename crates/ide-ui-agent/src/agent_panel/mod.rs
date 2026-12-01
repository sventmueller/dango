//! The AI panel of the sidebar: under its title, which offers a new session, one list of the folder's sessions, those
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
use ide_ui_common::{
    workbench::{Panel, Panels},
    workspace_host::{AsWorkspace, Workspace},
};
pub use rows::{flipped, section_label, small_label, spacer};
use sessions::Source;
pub(crate) use store::{
    agent_id_of, is_bookmarked_in, past_sessions_cached, read_past, record, remove, rename, set_archived,
    set_bookmarked, upsert,
};
pub use store::{is_bookmarked, past_session, wait_for_writes};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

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
    show_archived: Cell<bool>,
    scheduled: Cell<bool>,
    /// The latest reading of the lists, so that an older one a worker answers late is dropped.
    reading: Cell<u64>,
    agents: agents::Agents,
    held: HeldReload,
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

/// The panel with the id `key` among those `state` holds.
fn panel_by_key(state: &crate::State, key: usize) -> Option<Rc<AgentPanel>> {
    state.agent_panels.panels.borrow().iter().find(|p| p.id == key).cloned()
}

/// Puts the AI panel of the window's folder in place of the Agents page.
pub fn attach(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    let state = crate::host::state();
    (state.agent_panels.panels.borrow_mut()).retain(|p| p.controller.is_open() && p.controller != *controller);
    let Some(root) = controller.project_root() else { return };
    let panel = AgentPanel::new(&state, controller, root);
    controller.set_panel_page(Panel::Agents, &panel.view);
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
    if panel.held.holds(&panel.sessions) || panel.scheduled.replace(true) {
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
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes the bookmarks `marks`.
fn write_bookmarks(marks: &BTreeSet<String>) -> std::io::Result<()> {
    write_bookmarks_to(&bookmarks_file(), marks)
}

fn write_bookmarks_to(file: &Path, marks: &BTreeSet<String>) -> std::io::Result<()> {
    ide_core::atomic_write::write(file, &serde_json::to_vec(marks).unwrap_or_default())
}

/// The sessions of `cwd` that can be resumed, newest first: the index's, then — experimental — those the CLI saved
/// from a terminal. Reads the disk; the main thread takes `past_sessions_cached`.
pub(crate) fn past_sessions(cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let mut past: Vec<(Resume, SystemTime)> = index
        .list(&ide_thread::Filter::default())
        .into_iter()
        .filter(|e| e.cwd.as_deref() == Some(cwd))
        .filter_map(|e| {
            let session = e.session.as_deref()?;
            Some((indexed(e, session, transcript(cwd, session)), e.last_activity))
        })
        .collect();
    let known: BTreeSet<String> = past.iter().map(|(r, _)| r.session.clone()).collect();
    for session in terminal_sessions(cwd) {
        if known.contains(&session.id) {
            continue;
        }
        let modified = session.modified;
        past.push((from_terminal(session), modified));
    }
    let known: BTreeSet<String> = past.iter().map(|(r, _)| r.session.clone()).collect();
    past.extend(
        crate::codex::past_threads(cwd)
            .into_iter()
            .filter(|(r, _)| !known.contains(&r.session)),
    );
    past.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    past.truncate(limit);
    past
}

/// The session `session` of `cwd` as `past_sessions` lists it, read without listing the others.
pub(crate) fn find_past_session(index: &ThreadIndex, cwd: &Path, session: &str) -> Option<Resume> {
    find_past_in(index, &config_dir(), cwd, session, || crate::codex::past_threads(cwd))
}

/// `find_past_session` with the CLI's configuration folder `config` and the folder's Codex threads from `codex`.
fn find_past_in(
    index: &ThreadIndex,
    config: &Path,
    cwd: &Path,
    session: &str,
    codex: impl FnOnce() -> Vec<(Resume, SystemTime)>,
) -> Option<Resume> {
    let entry = index
        .list(&ide_thread::Filter::default())
        .into_iter()
        .find(|e| e.cwd.as_deref() == Some(cwd) && e.session.as_deref() == Some(session));
    if let Some(entry) = entry {
        return Some(indexed(entry, session, transcript_in(config, cwd, session)));
    }
    if let Some(past) = ide_claude::history::find(config, cwd, session) {
        return Some(from_terminal(past));
    }
    codex()
        .into_iter()
        .filter(|(resume, _)| resume.session == session)
        .min_by_key(|(_, when)| std::cmp::Reverse(*when))
        .map(|(resume, _)| resume)
}

fn indexed(entry: &ide_thread::IndexEntry, session: &str, transcript: Option<std::path::PathBuf>) -> Resume {
    Resume {
        transcript,
        session: session.to_string(),
        thread: Some(entry.id.clone()),
        title: Some(entry.title.clone()).filter(|t| !t.is_empty()),
        agent: None,
    }
}

fn from_terminal(session: ide_claude::history::PastSession) -> Resume {
    Resume {
        title: session.heading(),
        session: session.id,
        thread: None,
        transcript: Some(session.path),
        agent: None,
    }
}

fn config_dir() -> std::path::PathBuf {
    ide_claude::history::config_dir(&ide_ui_common::workspace_host::environment(std::time::Duration::ZERO))
}

/// The sessions the CLI saved for `cwd`, as its own session list shows them; experimental.
fn terminal_sessions(cwd: &Path) -> Vec<ide_claude::history::PastSession> {
    ide_claude::history::list(&config_dir(), cwd)
}

fn transcript(cwd: &Path, session: &str) -> Option<std::path::PathBuf> {
    transcript_in(&config_dir(), cwd, session)
}

fn transcript_in(config: &Path, cwd: &Path, session: &str) -> Option<std::path::PathBuf> {
    if session.contains('/') {
        return None;
    }
    let path = config
        .join("projects")
        .join(ide_claude::history::project_folder(cwd))
        .join(format!("{session}.jsonl"));
    path.is_file().then_some(path)
}

impl AgentPanel {
    /// The panel of `controller`'s window on the folder `root`, under an id `state` never gave out before.
    fn new(state: &crate::State, controller: &Workspace, root: std::path::PathBuf) -> Rc<AgentPanel> {
        let mtm = controller.mtm();
        let agents = agents::Agents::new(controller);
        let (sessions, sessions_source) = sessions::outline(mtm);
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
            show_archived: Cell::new(false),
            scheduled: Cell::new(false),
            reading: Cell::new(0),
            agents,
            held: HeldReload::default(),
        });
        let weak = Rc::downgrade(&panel);
        HeldReload::watch(&panel.view, move || {
            if let Some(panel) = weak.upgrade()
                && panel.held.catch_up(&panel.sessions)
            {
                panel.reload_soon(&crate::host::state());
            }
        });
        panel.sessions_source.set_panel(panel.id);
        let scroll = scroll(mtm, &panel.sessions);
        panel.view.addArrangedSubview(&scroll);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll
            .widthAnchor()
            .constraintEqualToAnchor_constant(&panel.view.widthAnchor(), -SIDE - ACCESSORY_INSET)
            .setActive(true);
        panel.sessions.setAccessibilityLabel(Some(&ns(t("Sitzungen"))));
        controller.set_panel_accessory(Panel::Agents, &panel.agents.new_session_button());
        panel
    }

    /// Reads the index and the open tabs `state` holds again and shows them.
    fn reload(&self, state: &crate::State) {
        self.reading.set(self.reading.get() + 1);
        self.show(state, Lists::read(&self.root, self.show_archived.get()));
    }

    /// `reload` with the files read on a worker thread, as the transcripts of a folder take long to read; the newest
    /// reading wins.
    fn reload_soon(&self, state: &crate::State) {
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

    /// Shows `lists` with the open tabs `state` holds.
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
    terminal: Vec<ide_claude::history::PastSession>,
    /// The Codex threads of the folder the running Codex last named.
    codex: Vec<(Resume, SystemTime)>,
    bookmarks: BTreeSet<String>,
}

impl Lists {
    fn read(root: &Path, archived: bool) -> Lists {
        Lists {
            index: ThreadIndex::open(&ThreadIndex::default_dir()),
            archived,
            terminal: if archived { Vec::new() } else { terminal_sessions(root) },
            codex: if archived {
                Vec::new()
            } else {
                crate::codex::past_threads(root)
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
    fn one_past_session_is_found_where_the_listing_would_take_it_from() {
        let dir = ide_core::testing::scratch("find-past");
        let cwd = Path::new("/work/find-past");
        let config = dir.path().join("config");
        let folder = config.join("projects").join(ide_claude::history::project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let prompt = r#"{"type":"user","uuid":"u","message":{"role":"user","content":[{"type":"text","text":"From a terminal"}]}}"#;
        for session in ["indexed", "terminal"] {
            std::fs::write(folder.join(format!("{session}.jsonl")), prompt).unwrap();
        }
        let mut index = ThreadIndex::open(&dir.path().join("threads"));
        let entry = |id: &str, session: &str, archived: bool| ide_thread::IndexEntry {
            id: ide_thread::ThreadId::from(id),
            title: "Kept".into(),
            agent: "claude".into(),
            group: None,
            archived,
            last_activity: SystemTime::UNIX_EPOCH,
            status: ide_thread::Status::default(),
            session: Some(session.into()),
            cwd: Some(cwd.to_path_buf()),
            cost_usd: None,
        };
        index.upsert(entry("t1", "indexed", false)).unwrap();
        index.upsert(entry("t2", "archived", true)).unwrap();
        let codex = || {
            let thread = Resume {
                session: "codex".into(),
                thread: None,
                title: Some("Codex".into()),
                transcript: None,
                agent: Some("codex".into()),
            };
            vec![(thread, SystemTime::UNIX_EPOCH)]
        };
        let find = |session: &str| find_past_in(&index, &config, cwd, session, codex);

        let indexed = find("indexed").unwrap();
        assert_eq!(indexed.thread, Some(ide_thread::ThreadId::from("t1")));
        assert_eq!(indexed.title.as_deref(), Some("Kept"));
        assert_eq!(indexed.transcript, Some(folder.join("indexed.jsonl")));
        let terminal = find("terminal").unwrap();
        assert_eq!(
            (terminal.thread, terminal.title),
            (None, Some("From a terminal".into()))
        );
        assert_eq!(terminal.transcript, Some(folder.join("terminal.jsonl")));
        assert_eq!(find("codex").unwrap().agent.as_deref(), Some("codex"));
        assert!(find("archived").is_none(), "the listing leaves archived threads out");
        assert!(find("missing").is_none());
    }
}
