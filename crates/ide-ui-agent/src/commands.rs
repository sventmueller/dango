//! The `/` commands of an AI tab (E146, E203): the ones the agent lists itself, the `/` menu, and what a typed
//! command does, which `dialogs::resolve` decides by the route the tab's agent runs over.

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_thread::{EntryKind, Lane};
use ide_ui_common::util::{main_soon, ns};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSMenu;
use splat_i18n::t;

use crate::acp::Agent;
use crate::dialogs::{Actions, CommandAction, Route, Typed};
use crate::tab::AgentTab;

impl AgentTab {
    /// The route the tab's agent runs over. A tab of the Codex or OpenCode choice whose session does not run yet
    /// takes the route of their own servers, which the choice starts where it can.
    pub(crate) fn route(&self) -> Route {
        let Agent::Acp(agent) = &self.agent else {
            return if self.agent.is_own() { Route::Own } else { Route::Claude };
        };
        let state = self.state.borrow();
        let source = state.source();
        if source.codex().is_some() {
            Route::Codex
        } else if source.opencode().is_some() {
            Route::OpenCode
        } else if source.acp().is_some() {
            Route::Acp
        } else if agent.id == crate::codex::PRESET {
            Route::Codex
        } else if agent.id == crate::opencode::PRESET {
            Route::OpenCode
        } else {
            Route::Acp
        }
    }

    /// The slash commands the agent offers itself.
    pub(crate) fn agent_commands(&self) -> Vec<(String, String)> {
        let opencode = self.state.borrow().source().opencode();
        if let Some(session) = opencode {
            return session
                .capabilities()
                .commands
                .iter()
                .map(|c| (c.name.clone(), c.description.clone().unwrap_or_default()))
                .collect();
        }
        if self.agent.is_acp() {
            self.acp_commands()
        } else if self.agent.is_own() {
            vec![(
                "compact".to_string(),
                t("Ältere Züge zu einer Zusammenfassung verdichten").to_string(),
            )]
        } else {
            let state = self.state.borrow();
            let Some(caps) = state.claude_caps() else {
                return Vec::new();
            };
            if caps.commands.is_empty() {
                caps.slash_commands.iter().map(|c| (c.clone(), String::new())).collect()
            } else {
                caps.commands
                    .iter()
                    .map(|c| (c.name.clone(), c.description.clone()))
                    .collect()
            }
        }
    }

    /// The commands the `/` menu offers: the agent's own, the overlays' and the actions', with their descriptions.
    pub(crate) fn known_commands(&self) -> Vec<(String, String)> {
        let caps = self.state.borrow().acp_caps().cloned();
        crate::dialogs::menu(self.route(), caps.as_ref(), self.agent_commands())
    }

    /// The slash menu, without showing it.
    pub(crate) fn slash_items(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm);
        menu.setAutoenablesItems(false);
        let commands = self.known_commands();
        if commands.is_empty() {
            let none = self.menu_item(&menu, t("Noch keine Befehle bekannt"), sel!(ideAgentPickCommand:), -1);
            none.setEnabled(false);
        }
        for (n, (name, description)) in commands.iter().enumerate() {
            let tag = isize::try_from(n).unwrap_or(-1);
            let entry = self.menu_item(&menu, &format!("/{name}"), sel!(ideAgentPickCommand:), tag);
            if !description.is_empty() {
                entry.setToolTip(Some(&ns(description)));
            }
        }
        self.state.borrow_mut().offered_mut().commands = commands.into_iter().map(|(n, _)| n).collect();
        menu
    }

    /// What `typed` becomes in this tab.
    pub(crate) fn resolve_typed(&self, typed: &str) -> Typed {
        let caps = self.state.borrow().acp_caps().cloned();
        crate::dialogs::resolve(typed, self.route(), caps.as_ref(), &self.agent_commands())
    }

    /// Does what the typed command `typed` stands for: opens its overlay, runs its action or hands it to the agent
    /// as a command, and empties the composer; false for what goes to the agent as text.
    pub(crate) fn run_typed(&self, typed: &str) -> bool {
        match self.resolve_typed(typed) {
            Typed::Dialog(dialog, rest) => {
                self.composer.clear();
                self.open_dialog_with(dialog, &rest);
                true
            }
            Typed::Action(action, rest) => {
                self.composer.clear();
                self.run_command(action, &rest);
                true
            }
            Typed::Command { name, text } => self.send_command(&name, &text),
            Typed::Text => false,
        }
    }

    /// Hands the agent's own command `name` with `text` to the agent; false where the source has no way for
    /// commands, so it goes as text.
    fn send_command(&self, name: &str, text: &str) -> bool {
        let sent = self.state.borrow().source().send_command(name, text);
        let Some(sent) = sent else { return false };
        self.composer.clear();
        if let Err(why) = sent {
            self.tell(&why.0);
        }
        true
    }

    /// Runs `action` with `rest`, what was typed after its command.
    pub(crate) fn run_command(&self, action: CommandAction, rest: &str) {
        match action {
            CommandAction::Tasks => self.show_work(crate::work::Part::All, None),
            CommandAction::New => self.open_new_session(),
            CommandAction::Undo => self.undo_last_turn(),
            CommandAction::Diff => {
                if let Some(controller) = self.controller() {
                    use ide_ui_common::workbench::Panels as _;
                    controller.activate_panel(ide_ui_common::workbench::Panel::Git);
                }
            }
            CommandAction::Rename => self.rename_everywhere(rest),
            CommandAction::Fork => self.fork(),
            CommandAction::Archive => {
                let question = if self.on_shared_codex() {
                    t("Sitzung archivieren? Sie verschwindet auch auf dem Handy.")
                } else {
                    t("Sitzung archivieren?")
                };
                if crate::dialogs::confirm(self.mtm, question, t("Archivieren")) {
                    self.act(|actions, done| actions.archive(done), AgentTab::close_own_tab);
                }
            }
            CommandAction::Delete => {
                let question = if self.on_shared_codex() {
                    t("Sitzung endgültig löschen? Sie verschwindet auch auf dem Handy.")
                } else {
                    t("Sitzung endgültig löschen?")
                };
                if crate::dialogs::confirm(self.mtm, question, t("Löschen")) {
                    self.act(|actions, done| actions.delete(done), AgentTab::close_own_tab);
                }
            }
            CommandAction::Compact => self.act(|actions, done| actions.compact(done), |_| {}),
            CommandAction::Init => self.act(|actions, done| actions.init(done), |_| {}),
            CommandAction::Plan => {
                let text = rest.to_string();
                self.act(move |actions, done| actions.plan(&text, done), |_| {});
            }
        }
    }

    /// Runs `work` on the agent's actions; `then` once it is done, or the reason it failed as a notice.
    fn act(&self, work: impl FnOnce(&dyn Actions, crate::dialogs::Done<()>), then: impl FnOnce(&AgentTab) + 'static) {
        let done = self.on_main(move |tab, result: Result<(), Explained>| match result {
            Ok(()) => then(tab),
            Err(why) => tab.tell(&why.0),
        });
        work(&*crate::dialogs::actions_of(self), Box::new(done));
    }

    /// Calls `then` with the tab and the value on the main thread, while the tab is open.
    fn on_main<T: Send + 'static>(&self, then: impl FnOnce(&AgentTab, T) + 'static) -> impl FnOnce(T) + Send + 'static {
        let bound = MainThreadBound::new((self.me.borrow().clone(), then), self.mtm);
        move |value| {
            main_soon(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let (tab, then) = bound.into_inner(mtm);
                if let Some(tab) = tab.upgrade() {
                    then(&tab, value);
                }
            });
        }
    }

    /// Shows `text` as a notice of the tab's window.
    fn tell(&self, text: &str) {
        if let Some(controller) = self.controller() {
            ide_ui_common::workspace_host::Notices::show_notice(&controller, text);
        }
    }

    /// Opens a new session of the tab's agent in another tab and moves the keyboard focus to its composer.
    fn open_new_session(&self) {
        if let Some(controller) = self.controller()
            && let Some(tab) = crate::open_agent(&controller, self.agent.clone(), None)
        {
            tab.focus_composer();
        }
    }

    /// Branches the conversation off in the agent and continues the branch in a new tab.
    fn fork(&self) {
        let done = self.on_main(|tab, result: Result<crate::source::Resume, Explained>| match result {
            Ok(resume) => {
                if let Some(controller) = tab.controller() {
                    crate::open_agent(&controller, tab.agent.clone(), Some(resume));
                }
            }
            Err(why) => tab.tell(&why.0),
        });
        crate::dialogs::actions_of(self).fork(Box::new(done));
    }

    /// Names the session `name`, or what the user types when it is empty, in the tab and in the agent's store.
    fn rename_everywhere(&self, name: &str) {
        let name = if name.is_empty() {
            match crate::ask_text(self.mtm, t("Sitzung umbenennen"), &self.title()) {
                Some(name) => name,
                None => return,
            }
        } else {
            name.to_string()
        };
        self.set_title(&name);
        self.act(move |actions, done| actions.rename(&name, done), |_| {});
    }

    /// Takes the last prompt back, its conversation and code as far as the agent and the checkpoints allow (I6).
    fn undo_last_turn(&self) {
        if self.status() != ide_thread::Status::Idle {
            return self.tell(t("Erst wenn der Agent fertig ist."));
        }
        let thread = self.snapshot();
        let last = thread
            .entries(&Lane::Main)
            .iter()
            .rev()
            .find(|entry| matches!(entry.kind, EntryKind::UserMessage(_)))
            .cloned();
        let Some(last) = last else { return };
        if !self.conversation_rewindable(&last) {
            return self.tell(t("Dieser Zug lässt sich nicht zurücknehmen."));
        }
        let last = last.id.get();
        if crate::dialogs::confirm(self.mtm, t("Den letzten Zug zurücknehmen?"), t("Zurücknehmen")) {
            self.rewind(last, 3);
        }
    }

    /// Whether the session runs on Codex's shared server, which the phone reaches through Remote Control (E148).
    fn on_shared_codex(&self) -> bool {
        self.codex_session().is_some_and(|session| session.launch().shared)
    }

    /// Closes the tab, after its session was archived or deleted.
    fn close_own_tab(&self) {
        if let (Some(controller), Some(id)) = (self.controller(), self.tab_id.get()) {
            use ide_ui_common::workspace_host::Tabs;
            controller.close_tab(id);
        }
    }
}
