//! The Mac's following of the server's tab list as `server_tabs` does it, without windows (E439): the lists read, the
//! plan worked out by `tabs::plan` over the Mac's tabs, its steps carried out on the harness's windows and
//! towards the server, the closes kept in a file until the list lacks them (C11), a new generation of the server's
//! state taken as a reason to register rather than close (C16); and the app's restart over its files.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_thread::ThreadId;
use ide_wire::{TabEntry, TabKind, TabList};

use super::super::way::Way;
use super::net::Net;
use super::pump::Pump;
use super::registry::Registry;
use super::{Mac, View, WAIT, Win, World};
use crate::tabs::plan::{self, Closing, Shown, Step};
use crate::tabs::{Bindings, Local};

impl Mac {
    pub(super) fn new(net: &Arc<Net>, pump: &Rc<Pump>) -> Mac {
        let agents = Rc::default();
        let tabs = Rc::new(Bindings::default());
        let registry = Rc::new(Registry {
            agents: Rc::clone(&agents),
            net: Arc::clone(net),
            pump: Rc::clone(pump),
            tabs: Rc::clone(&tabs),
            workspaces: Default::default(),
        });
        Mac {
            agents,
            tabs,
            registry,
            windows: Vec::new(),
            tabs_due: false,
        }
    }

    /// The Mac's tabs of `workspace` as the plan knows them, in the window's order.
    pub(super) fn shown(&self, workspace: &str) -> Vec<Shown> {
        (self.windows.iter())
            .filter(|win| win.workspace == workspace)
            .map(|win| match &win.view {
                View::Agent { tab, .. } => Shown {
                    local: win.local.clone(),
                    title: win.title.clone(),
                    conversation: tab.thread().session().map(str::to_owned),
                    agent: Some("claude".into()),
                    terminal: None,
                    started: true,
                },
                View::Terminal { terminal, started } => Shown {
                    local: win.local.clone(),
                    title: win.title.clone(),
                    conversation: None,
                    agent: None,
                    terminal: *terminal,
                    started: *started,
                },
            })
            .collect()
    }
}

impl World {
    /// The server keeps a workspace of `folder`, trusted or not, whose agent tabs open as the server's (E437).
    pub(super) fn workspace(&mut self, folder: &Path, trust: bool) -> String {
        std::fs::create_dir_all(folder).expect("the workspace's folder");
        let id = self.server().workspace(folder, trust);
        (self.mac.registry.workspaces.borrow_mut()).insert(folder.to_path_buf(), id.clone());
        id
    }

    /// Opens a terminal tab of `workspace` in `folder` through the server.
    pub(super) fn open_terminal(&mut self, workspace: &str, folder: &Path) -> u64 {
        let view = self.opened as u64 + 1000;
        self.opened += 1;
        let local = Local::Terminal(view);
        let key = format!("terminal-{}", ThreadId::new());
        self.mac.tabs.kept_mut().keys.insert(local.clone(), key.clone());
        let opening = ide_server_client::TabOpening::Terminal {
            spec: Some(spec(folder)),
        };
        let client = self.net.client().expect("a connection");
        let entry = match client.open_tab(&key, workspace, opening, None, None, WAIT) {
            ide_server_client::SessionOutcome::Answered(entry) => entry,
            other => panic!("the server opens the terminal: {other:?}"),
        };
        self.mac.tabs.bind(&entry.id, local.clone(), Some(&entry.title));
        self.mac.windows.push(Win {
            local,
            workspace: workspace.to_owned(),
            title: entry.title.clone(),
            view: View::Terminal {
                terminal: entry.terminal,
                started: entry.runs(),
            },
        });
        view
    }

    /// Reads the server's lists and makes the Mac's tabs show them, as `server_tabs::read` and `apply::lists` do.
    pub(super) fn follow(&mut self) {
        let Some(client) = self.net.client().filter(|client| client.keeps_tabs()) else {
            return;
        };
        let Ok(lists) = client.tabs(None, WAIT) else {
            return;
        };
        if let Some(sessions) = self.net.sessions(WAIT) {
            self.mac.agents.asleep.listed(&None, &sessions);
        }
        self.took_in(&client, &lists);
        for list in &lists {
            self.follow_list(&client, list);
        }
        self.pump.drain();
        self.look();
    }

    /// Takes in the server's generation (C16) and sends again the closes it has not taken (C11).
    fn took_in(&mut self, client: &ide_server_client::Client, lists: &[TabList]) {
        let epoch = lists.first().map_or("", |list| list.epoch.as_str());
        let renewed = self.mac.tabs.kept_mut().new_epoch(None, epoch);
        if renewed {
            self.mac.tabs.renew(None);
            self.save_closes();
        }
        let removed = self.mac.tabs.kept_mut().forget_closed(None, lists);
        if !removed.is_empty() {
            self.save_closes();
        }
        let due = self.mac.tabs.kept_mut().due_closes(None, lists);
        for closing in due {
            let taken = matches!(
                client.close_tab(&closing.id, WAIT),
                Ok(()) | Err(ide_server_client::AskError::Refused(_))
            );
            if taken && closing.workspace.is_empty() && self.mac.tabs.kept_mut().closing.remove(&closing) {
                self.save_closes();
            }
        }
    }

    fn follow_list(&mut self, client: &ide_server_client::Client, list: &TabList) {
        let shown = self.mac.shown(&list.workspace);
        let (steps, running) = {
            let mut kept = self.mac.tabs.kept_mut();
            let steps = plan::plan(list, None, &shown, &mut kept);
            let running: Vec<(Local, bool)> = (list.tabs.iter())
                .filter(|entry| entry.kind == TabKind::Agent && entry.runs())
                .filter_map(|entry| Some((kept.bound.get(&entry.id).cloned()?, self.sleeps(entry))))
                .collect();
            (steps, running)
        };
        for step in steps {
            self.carry(client, list, step);
        }
        for win in &self.mac.windows {
            let runs = running.iter().find(|(local, _)| *local == win.local);
            match (&win.view, runs) {
                (View::Agent { tab, .. }, Some((_, true))) => tab.server_tab_rests(),
                (View::Agent { tab, .. }, Some((_, false))) => tab.server_tab_runs(),
                _ => {}
            }
        }
    }

    /// Carries out `step` of the plan of `list`, as `apply::carry` does.
    fn carry(&mut self, client: &ide_server_client::Client, list: &TabList, step: Step) {
        match step {
            Step::Bind(..) => {}
            Step::Open(entry) => self.open_entry(&list.workspace, &entry),
            Step::Close(local) => {
                if let Some(at) = self.mac.windows.iter().position(|win| win.local == local) {
                    let win = self.mac.windows.remove(at);
                    if let View::Agent { tab, .. } = win.view {
                        tab.close();
                    }
                }
            }
            Step::Retitle(local, title) => {
                if let Some(win) = self.mac.windows.iter_mut().find(|win| win.local == local) {
                    win.title = title;
                }
            }
            Step::Rename(id, title, revision) => {
                let _ = client.rename_tab(&id, &title, revision, WAIT);
            }
            Step::Move(id, to, revision) => {
                let _ = client.move_tab(&id, to, revision, WAIT);
            }
            Step::Register(local, known) => {
                if let Ok(entry) = client.register_tab(&known, WAIT) {
                    self.mac.tabs.bind(&entry.id, local, Some(&entry.title));
                }
            }
            Step::Reorder(locals) => {
                let (mut ours, others): (Vec<Win>, Vec<Win>) = std::mem::take(&mut self.mac.windows)
                    .into_iter()
                    .partition(|win| locals.contains(&win.local));
                ours.sort_by_key(|win| locals.iter().position(|local| *local == win.local));
                self.mac.windows = others.into_iter().chain(ours).collect();
                self.mac.tabs.kept_mut().ordered(list);
            }
        }
    }

    /// Opens the server's tab `entry`, which the Mac does not show: an agent tab that joins its session where it runs,
    /// else waits to continue its conversation until it comes to the front, locked where its folder is not trusted
    /// (E441); a terminal that shows the server's.
    fn open_entry(&mut self, workspace: &str, entry: &TabEntry) {
        if entry.kind == TabKind::Terminal {
            let view = self.opened as u64 + 1000;
            self.opened += 1;
            self.mac.tabs.bind(&entry.id, Local::Terminal(view), Some(&entry.title));
            self.mac.windows.push(Win {
                local: Local::Terminal(view),
                workspace: workspace.to_owned(),
                title: entry.title.clone(),
                view: View::Terminal {
                    terminal: entry.terminal,
                    started: entry.runs(),
                },
            });
            return;
        }
        let folder = (self.mac.registry.workspaces.borrow().iter())
            .find(|(_, id)| id.as_str() == workspace)
            .map(|(folder, _)| folder.clone())
            .unwrap_or_else(|| self.agent.folder());
        let thread = ThreadId::new();
        let tab = self.agent_tab(thread.clone(), &folder);
        tab.set_trusted(entry.trusted);
        self.mac
            .tabs
            .bind(&entry.id, Local::Agent(thread.to_string()), Some(&entry.title));
        self.push_agent(thread, &folder, workspace.to_owned(), entry.title.clone(), &tab);
        match &entry.conversation {
            Some(_) if !entry.runs() => tab.rest(),
            Some(conversation) if self.sleeps(entry) => tab.come_back(conversation),
            _ => tab.start(),
        }
    }

    /// The user closes the Mac's tab `local`: the server's tab it showed closes on every device, the close kept on
    /// disk until the server's list lacks it (E438, C11).
    pub(super) fn close_tab(&mut self, local: &Local) {
        let at = (self.mac.windows.iter().position(|win| win.local == *local)).expect("the tab shows");
        let win = self.mac.windows.remove(at);
        if let View::Agent { tab, .. } = &win.view {
            tab.close();
        }
        let Some(id) = self.mac.tabs.tab_of(local) else {
            return;
        };
        let closing = {
            let mut kept = self.mac.tabs.kept_mut();
            kept.bound.remove(&id);
            kept.titles.remove(&id);
            let closing = Closing {
                server: None,
                workspace: kept.workspace_of(&id).unwrap_or_default(),
                id,
            };
            kept.closing.insert(closing.clone());
            closing
        };
        self.save_closes();
        if let Some(client) = self.net.client().filter(|client| client.is_open()) {
            let _ = client.close_tab(&closing.id, WAIT);
        }
    }

    fn closes_file(&self) -> PathBuf {
        self.dir.path().join("server-tab-closes.json")
    }

    fn save_closes(&self) {
        let closes: Vec<Closing> = self.mac.tabs.kept_mut().closing.iter().cloned().collect();
        ide_core::atomic_write::write_json(&self.closes_file(), &closes).expect("the closes are kept");
    }

    /// The app is killed and launched again: only its files carry over, the tabs' outboxes, the closes it kept and
    /// its windows' tabs as the session records them; a tab with prompts that waited starts at once, the rest wait
    /// until they come to the front.
    pub(super) fn relaunch(&mut self) {
        self.pump.drain();
        let windows = std::mem::take(&mut self.mac.windows);
        self.mac = Mac::new(&self.net, &self.pump);
        let closes: Vec<Closing> = (ide_core::atomic_write::read_json(&self.closes_file()))
            .expect("the closes read")
            .unwrap_or_default();
        self.mac.tabs.kept_mut().closing.extend(closes);
        let mut waiting = Vec::new();
        for win in windows {
            let view = match win.view {
                View::Agent { folder, outbox, .. } => {
                    let Local::Agent(thread) = &win.local else { continue };
                    let thread = ThreadId::from(thread.as_str());
                    let tab = self.agent_tab(thread, &folder);
                    if !tab.queued().is_empty() || !tab.unclear().is_empty() {
                        waiting.push(Rc::clone(&tab));
                    } else {
                        tab.rest();
                    }
                    View::Agent { tab, folder, outbox }
                }
                View::Terminal { .. } => View::Terminal {
                    terminal: None,
                    started: false,
                },
            };
            self.mac.windows.push(Win { view, ..win });
        }
        if self.net.is_up() {
            self.connected();
        }
        for tab in waiting {
            tab.start();
        }
        self.pump.drain();
    }
}

/// A terminal of the login shell in `folder`.
fn spec(folder: &Path) -> ide_wire::TerminalSpec {
    ide_wire::TerminalSpec {
        program: ide_wire::TerminalProgram::LoginShell("/bin/sh".into()),
        cwd: folder.to_path_buf(),
        columns: 80,
        rows: 24,
        env: Vec::new(),
        shell_integration: false,
        ssh_integration: false,
        scrollback: 1000,
        name: None,
    }
}
