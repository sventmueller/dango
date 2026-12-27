//! The Agents panel of the sidebar: under its title, which offers a new session, one list of the folder's sessions, those
//! of AI tabs and of CLIs, with an archive behind the list's context menu (E68).

mod store;

use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime};

use ide_thread::{IndexEntry, ThreadId};
use ide_ui_common::reading::Ended;
use ide_ui_common::util::{main_after, main_soon};
use ide_ui_common::workspace_host::{AsWorkspace, Notices, Workspace};

use crate::panel::sessions::{Inputs, Model, OpenTab};
use crate::panel::{AgentPanel, PanelOwner};
use crate::thread_records::Lists;
use crate::{AgentKey, AgentTab, State};

pub use crate::panel::rows::small_label;
pub use crate::thread_records::{PastSession, past_session, past_session_in_time};
pub use ide_ui_common::build::spacer;
pub use store::wait_for_writes;
pub(crate) use store::{
    is_bookmarked_in, past_sessions_cached, read_past, remove, rename, set_archived, set_bookmarked, upsert,
};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// Reads the lists of every panel `state` holds again in the background.
fn reload_all(state: &Rc<State>) {
    let panels = state.agent_panels.panels.borrow().clone();
    for panel in panels {
        if panel.controller.is_open() {
            panel.reload_soon(state);
        }
    }
}

/// Lets go of the panel of `controller`'s window, which closes, among those `state` holds.
pub(crate) fn detach(state: &State, controller: &Workspace) {
    (state.agent_panels.panels.borrow_mut()).retain(|p| p.controller.is_open() && p.controller != *controller);
}

/// Lets go of the Agents panel of the workspace, which is out of view, until [`attach`] builds it again.
pub fn release(state: &State, controller: &(impl AsWorkspace + ?Sized)) {
    detach(state, &controller.as_workspace());
}

/// Puts the Agents panel of the workspace's base path in place of the app's Agents page
/// (`ViewsHost::show_agents_panel`).
pub fn attach(state: &Rc<State>, controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    detach(state, controller);
    let Some(root) = controller.project_root() else { return };
    let holder = Rc::downgrade(state);
    let owner: Weak<dyn PanelOwner> = holder;
    let panel = AgentPanel::new(&state.agent_panels, &owner, controller, root);
    let accessory = panel.agents.new_session_button();
    crate::host::host().show_agents_panel(controller.id(), &panel.view, &accessory);
    state.agent_panels.panels.borrow_mut().push(panel.clone());
    store::read_bookmarks(state);
    panel.reload_soon(state);
}

/// Shows what changed in the sessions of `controller`'s window in its panel among those `state` holds, at most a few
/// times a second.
pub(crate) fn refresh(state: &Rc<State>, controller: &Workspace) {
    let Some(panel) = state.agent_panels.of(controller) else {
        return;
    };
    if panel.misses() || panel.scheduled.replace(true) {
        return;
    }
    let (key, back) = (panel.id, state.back(controller.mtm()));
    main_after(Duration::from_millis(400), move || {
        back.with(|state| {
            if let Some(panel) = state.agent_panels.by_key(key) {
                panel.scheduled.set(false);
                panel.reload_soon(state);
            }
        });
    });
}

/// Tells the Agents panel among those `state` holds and the workspace's sidebar and activity that sessions changed.
pub(crate) fn changed(state: &Rc<State>, controller: &Workspace) {
    refresh(state, controller);
    controller.refresh_activity();
}

impl AgentPanel {
    /// Reads the index and the open tabs `state` holds again and shows them.
    fn reload(&self, state: &State) {
        self.reading.borrow_mut().abandon();
        self.show(state, Lists::read(&self.root, self.shows_archive()));
    }

    /// `reload` with the files read on a worker thread, as the transcripts of a folder take long to read; asked for
    /// while one is read, it reads once more. A panel out of view reads once it comes into view.
    pub(crate) fn reload_soon(&self, state: &Rc<State>) {
        if self.misses() {
            return;
        }
        let Some(ticket) = self.reading.borrow_mut().begin() else {
            return;
        };
        let (key, root) = (self.id, self.root.clone());
        let back = state.back(self.controller.mtm());
        let spawned = ide_ui_common::util::spawn("agent-panel", move || {
            let lists = ide_core::lane::contained(|| Lists::read(&root, *ticket.source()));
            main_soon(move || {
                back.with(|state| {
                    let Some(panel) = state.agent_panels.by_key(key) else {
                        return;
                    };
                    let ended = panel.reading.borrow_mut().end(&ticket);
                    if let Ended::Current { again } = ended {
                        if let Some(lists) = lists {
                            panel.show(state, lists);
                        }
                        if again {
                            panel.reload_soon(state);
                        }
                    }
                });
            });
        });
        if spawned.is_err() {
            self.reload(state);
        }
    }

    fn show(&self, state: &State, lists: Lists) {
        let Some(controller) = self.controller.load() else {
            return;
        };
        if self.held.holds(&self.sessions) {
            return;
        }
        self.show_led(state);
        let tabs = state.tabs_of(&controller);
        let open: Vec<&dyn OpenTab> = tabs.iter().map(|tab| &**tab as &dyn OpenTab).collect();
        let model = Model::build(&Inputs {
            index: &lists.index,
            root: &self.root,
            tabs: &open,
            archived: lists.archived,
            terminal: lists.terminal,
            codex: lists.codex,
            bookmarks: &lists.bookmarks,
        });
        self.empty.setHidden(lists.archived || !model.is_empty());
        self.sessions_source.show(&self.sessions, model);
    }
}

impl OpenTab for AgentTab {
    fn key(&self) -> AgentKey {
        self.key
    }

    fn thread(&self) -> &ThreadId {
        self.thread_id()
    }

    fn title(&self) -> String {
        AgentTab::title(self)
    }

    fn session(&self) -> Option<String> {
        self.session_id()
    }

    fn entry(&self) -> IndexEntry {
        IndexEntry::of(&self.view_snapshot(), SystemTime::now())
    }
}
