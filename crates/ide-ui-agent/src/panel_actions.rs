//! What the user chooses in the Agents panel, done with the app's AI tabs.

use std::rc::Rc;

use ide_thread::ThreadId;
use ide_ui_common::util::{item, set_target};
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use splat_i18n::t;

use crate::agent_panel::{is_bookmarked_in, set_bookmarked};
use crate::panel::agents::Target;
use crate::panel::sessions::Node;
use crate::panel::{AgentPanel, PanelOwner};
use crate::thread_records::environment;
use crate::{AcpAgent, Agent, Resume, State};

impl PanelOwner for State {
    fn stop_led(&self) {
        crate::led::stop_all(self);
    }

    fn reload_soon(self: Rc<Self>, panel: &AgentPanel) {
        panel.reload_soon(&self);
    }

    fn open_row(self: Rc<Self>, panel: usize, node: Node) {
        let Some(panel) = self.agent_panels.by_key(panel) else {
            return;
        };
        let Some(controller) = panel.controller() else { return };
        match node {
            Node::Thread { tab: Some(key), .. } => {
                if let Some(tab) = self.tabs_of(&controller).into_iter().find(|t| t.key == key) {
                    tab.select();
                }
            }
            Node::Thread { entry, tab: None, .. } => {
                let Some(session) = entry.session.clone() else { return };
                let resume = Resume {
                    transcript: ide_session::history::transcript(&environment(), &panel.root, &session),
                    session,
                    thread: Some(entry.id.clone()),
                    title: Some(entry.title.clone()).filter(|t| !t.is_empty()),
                    agent: None,
                };
                crate::open_agent(&self, &controller, Agent::of_thread(&entry.agent), Some(resume));
            }
            Node::Past { resume, .. } => {
                let agent = match resume.agent.as_deref() {
                    Some(id @ (ide_session::agents::CODEX_PRESET | ide_session::agents::OPENCODE_PRESET)) => {
                        Agent::of_thread(id)
                    }
                    id => id.and_then(AcpAgent::find).map_or(Agent::Claude, Agent::Acp),
                };
                crate::open_agent(&self, &controller, agent, Some(resume));
            }
        }
    }

    fn toggle_archive(self: Rc<Self>, panel: usize) {
        if let Some(panel) = self.agent_panels.by_key(panel) {
            let archive = !panel.shows_archive();
            panel.reading.borrow_mut().point_at(archive);
            panel.reload_soon(&self);
        }
    }

    fn rename(self: Rc<Self>, mtm: MainThreadMarker, panel: usize, id: &ThreadId, listed: Option<&str>) {
        let open = (self.agent_panels.by_key(panel))
            .and_then(|p| p.controller())
            .and_then(|c| self.tabs_of(&c).into_iter().find(|t| t.thread_id() == id));
        let current = match &open {
            Some(tab) => tab.title(),
            None => listed.unwrap_or_default().to_string(),
        };
        let Some(name) = crate::popup::ask_text(
            mtm,
            t("Sitzung umbenennen"),
            &current,
            ide_ui_common::ui_size::current(),
        ) else {
            return;
        };
        match open {
            Some(tab) => tab.set_title(&name),
            None => crate::agent_panel::rename(&self, id, &name),
        }
    }

    fn set_archived(self: Rc<Self>, id: &ThreadId, archived: bool) {
        crate::agent_panel::set_archived(&self, id, archived);
    }

    fn is_bookmarked(self: Rc<Self>, id: &ThreadId) -> bool {
        is_bookmarked_in(&self, id)
    }

    fn set_bookmarked(self: Rc<Self>, id: &ThreadId, on: bool) {
        set_bookmarked(&self, id, on);
    }

    fn hand_over_item(&self, panel: usize, id: &ThreadId) -> Option<Retained<NSMenuItem>> {
        let controller = self.agent_panels.by_key(panel)?.controller()?;
        let tab = self
            .tabs_of(&controller)
            .into_iter()
            .find(|tab| tab.thread_id() == id)?;
        crate::handover::menu_entry(&tab)
    }

    fn panel(&self, panel: usize) -> Option<Rc<AgentPanel>> {
        self.agent_panels.by_key(panel)
    }

    fn session_menu(&self, target: &Target) -> Retained<NSMenu> {
        session_menu(target)
    }

    fn open_new(self: Rc<Self>, controller: &Workspace, id: &str) {
        if let Some(agent) = AcpAgent::find(id) {
            crate::open_agent(&self, controller, Agent::Acp(agent), None);
        }
    }

    fn manage_agents(&self, mtm: MainThreadMarker) {
        crate::host::host().show_agents_settings(mtm);
    }
}

/// Whether Claude's own program or its adapter is there; while the login shell's environment is still read, it counts as there.
fn claude_usable() -> bool {
    ide_ui_common::workspace_host::try_environment(std::time::Duration::ZERO)
        .is_none_or(|env| Agent::Claude.installed(&env, &ide_core::home()))
}

/// The agents a session can start with now: Claude, the own agent once it has a model, the presets that are ready
/// and the agents installed from the registry; then the way to the settings that install the others.
fn session_menu(target: &Target) -> Retained<NSMenu> {
    let mtm = target.mtm();
    let menu = NSMenu::new(mtm);
    if claude_usable() {
        menu.addItem(&item(mtm, "Claude", Some(sel!(ideNewClaudeThread:)), ""));
    }
    #[cfg(feature = "own-agent")]
    if crate::own_agent::default_choice().is_some() {
        menu.addItem(&item(mtm, t("Eigener Agent"), Some(sel!(ideNewOwnThread:)), ""));
    }
    for (n, (agent, _)) in crate::agent_search::preset_agents().into_iter().enumerate() {
        if agent.offered() && crate::agent_search::installed(&agent) {
            let entry = item(mtm, agent.name(), Some(sel!(ideNewAcpThread:)), "");
            entry.setTag(isize::try_from(n).unwrap_or(-1));
            menu.addItem(&entry);
        }
    }
    let installed: Vec<(String, String)> = AcpAgent::installed_entries()
        .into_iter()
        .map(|agent| (agent.id().to_string(), agent.name().to_string()))
        .collect();
    for (n, (_, name)) in installed.iter().enumerate() {
        let entry = item(mtm, name, Some(sel!(ideAgentsOpen:)), "");
        set_target(&entry, target);
        entry.setTag(isize::try_from(n).unwrap_or(-1));
        menu.addItem(&entry);
    }
    target.offer(installed.into_iter().map(|(id, _)| id).collect());
    if menu.numberOfItems() > 0 {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    let manage = item(mtm, t("Agenten verwalten …"), Some(sel!(ideAgentsManage:)), "");
    set_target(&manage, target);
    menu.addItem(&manage);
    menu
}
