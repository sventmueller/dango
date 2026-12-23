//! The tab's pop-up menus: the slash commands, the model and its effort, the mode, the past sessions and Remote
//! Control, and what each offered, so that the picked item's tag reads back.

use crate::tab_ref::TabRef;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use ide_session::{Handle, RemoteControl};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSView, NSWorkspace};
use objc2_foundation::NSURL;
use splat_i18n::{t, tf};

use super::acp::Agent;
use super::actions::{REMOTE_COPY, REMOTE_END, REMOTE_OPEN, copy_text, index_tag, pop_up};
use super::format;
use super::model::settings::{ANSWER_WITHIN, Setting};
use super::model::{effort_name, model_name, modes};
use super::tab::AgentTab;
use ide_thread::OptionValue;
use ide_ui_common::util::{item, main_after, ns, set_target};

/// Notes that the session was asked to run with `wire` for `setting`, which the user's choice keeps as `keep`, and has
/// the tab show the value in effect again when the session leaves the change unanswered (E431).
pub(crate) fn asked(tab: &AgentTab, setting: Setting, wire: &str, keep: &str) {
    tab.state.borrow_mut().ask(setting, wire, keep, Instant::now());
    let back = TabRef::of(tab);
    main_after(ANSWER_WITHIN + Duration::from_millis(100), move || {
        if let Some(tab) = back.get()
            && tab.state.borrow_mut().expire_asks(Instant::now())
        {
            tab.refresh_composer();
        }
    });
}

/// Keeps for the agent's next sessions the changes of model, effort and mode its session confirmed (E431).
pub(crate) fn keep_confirmed(tab: &AgentTab) {
    let confirmed = tab.state.borrow_mut().take_confirmed();
    if confirmed.is_empty() {
        return;
    }
    super::choices::remember(tab.identity.agent().id(), |choice| {
        for (setting, value) in confirmed {
            let slot = match setting {
                Setting::Model => &mut choice.model,
                Setting::Effort => &mut choice.effort,
                Setting::Mode => &mut choice.mode,
            };
            // The own agent keeps no effort of its own as an empty one: its provider's.
            *slot = Some(value).filter(|value| !value.is_empty());
        }
    });
}

/// What the menus offered, so the picked item's tag can be read.
#[derive(Debug, Default)]
pub(crate) struct Offered {
    pub(crate) commands: Vec<String>,
    pub(crate) models: Vec<String>,
    pub(crate) efforts: Vec<String>,
    pub(crate) modes: Vec<String>,
    pub(crate) past: Vec<crate::Resume>,
}

/// The tab's menus and what they offered last.
#[derive(Default)]
pub(crate) struct Menus {
    offered: RefCell<Offered>,
}

impl Menus {
    /// What the menus offer, to be set as one of them is built.
    #[cfg(feature = "own-agent")]
    pub(crate) fn offered_mut(&self) -> std::cell::RefMut<'_, Offered> {
        self.offered.borrow_mut()
    }

    pub(crate) fn offered(&self) -> std::cell::Ref<'_, Offered> {
        self.offered.borrow()
    }
}

#[cfg(feature = "selftest")]
impl Menus {
    /// Has the menus offered `models`, `efforts` and `modes`, as if they had shown.
    pub(crate) fn offer(&self, models: Vec<String>, efforts: Vec<String>, modes: Vec<String>) {
        let mut offered = self.offered.borrow_mut();
        offered.models = models;
        offered.efforts = efforts;
        offered.modes = modes;
    }
}

/// An item of `menu` titled `title` that sends `action` with `tag` to `tab`.
pub(crate) fn menu_item(
    tab: &AgentTab,
    menu: &NSMenu,
    title: &str,
    action: Sel,
    tag: isize,
) -> Retained<objc2_app_kit::NSMenuItem> {
    let entry = item(tab.mtm, title, Some(action), "");
    entry.setTag(tag);
    set_target(&entry, tab.views.target());
    menu.addItem(&entry);
    entry
}

impl Menus {
    /// `/`: the agent's slash commands.
    pub(crate) fn slash(&self, tab: &AgentTab, view: &NSView) {
        pop_up(&self.slash_items(tab), view);
    }

    /// The slash commands the agent offers and the overlays' commands, with their descriptions.
    pub(super) fn known_commands(&self, tab: &AgentTab) -> Vec<(String, String)> {
        let caps = tab.state.borrow().acp_caps().cloned();
        super::dialogs::menu(super::commands::route(tab), caps.as_ref(), self.agent_commands(tab))
    }

    /// The slash commands the agent offers itself.
    pub(crate) fn agent_commands(&self, tab: &AgentTab) -> Vec<(String, String)> {
        let handle = tab.state.borrow().source().handle();
        if let Some(commands) = handle.and_then(|handle| handle.commands()) {
            return commands;
        }
        if tab.identity.agent().is_acp() {
            return self.acp_commands(tab);
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return vec![(
                "compact".to_string(),
                t("Ältere Züge zu einer Zusammenfassung verdichten").to_string(),
            )];
        }
        let state = tab.state.borrow();
        state.claude_caps().map_or_else(Vec::new, |caps| caps.commands.clone())
    }

    /// The slash menu, without showing it.
    pub(super) fn slash_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let commands = self.known_commands(tab);
        if commands.is_empty() {
            let none = menu_item(
                tab,
                &menu,
                t("Noch keine Befehle bekannt"),
                sel!(ideAgentPickCommand:),
                -1,
            );
            none.setEnabled(false);
        }
        for (n, (name, description)) in commands.iter().enumerate() {
            let entry = menu_item(
                tab,
                &menu,
                &format!("/{name}"),
                sel!(ideAgentPickCommand:),
                index_tag(n),
            );
            if !description.is_empty() {
                entry.setToolTip(Some(&ns(description)));
            }
        }
        self.offered.borrow_mut().commands = commands.into_iter().map(|(n, _)| n).collect();
        menu
    }

    pub(crate) fn pick_command(&self, tab: &AgentTab, index: usize) {
        let Some(name) = self.offered.borrow().commands.get(index).cloned() else {
            return;
        };
        tab.views.composer().set_text(&format!("/{name} "));
        tab.focus_composer();
        tab.refresh_composer();
    }

    /// The model and effort pill: the models the CLI offers, then the effort levels of the current one.
    pub(crate) fn model(&self, tab: &AgentTab, view: &NSView) {
        pop_up(&self.model_items(tab), view);
    }

    /// The model pill's menu, without showing it.
    pub(super) fn model_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        if tab.identity.agent().is_acp() {
            return self.acp_model_items(tab);
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return crate::own::own_model_items(tab);
        }
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let (models, efforts, current, checked, effort) = {
            let state = tab.state.borrow();
            let current = state
                .thread()
                .model()
                .map(str::to_string)
                .or_else(|| state.picks().model().map(str::to_string));
            let known = state.claude_caps().map_or(&[][..], |caps| &caps.models[..]);
            let models: Vec<(String, String, String)> = known
                .iter()
                .map(|m| (m.value.clone(), m.name.clone(), m.description.clone()))
                .collect();
            let checked = current.as_deref().and_then(|current| {
                let values: Vec<&str> = known.iter().map(|m| m.value.as_str()).collect();
                running_choice(&values, current)
            });
            let supported = checked
                .map(|at| &known[at])
                .map(|m| m.efforts.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| ["low", "medium", "high", "xhigh", "max"].map(str::to_string).to_vec());
            let effort = state
                .thread()
                .effort()
                .map(str::to_string)
                .or_else(|| state.picks().effort().map(str::to_string));
            (models, supported, current, checked, effort)
        };
        let heading = menu_item(tab, &menu, t("Modell"), sel!(ideAgentPickModel:), -1);
        heading.setEnabled(false);
        if models.is_empty() {
            let shown = current
                .as_deref()
                .map_or_else(|| t("Standardmodell").to_string(), model_name);
            let entry = menu_item(tab, &menu, &shown, sel!(ideAgentPickModel:), -1);
            entry.setEnabled(false);
        }
        for (n, (value, name, description)) in models.iter().enumerate() {
            let shown = if value == "default" && name.starts_with("Default") {
                t("Standard (empfohlen)")
            } else {
                name
            };
            let entry = menu_item(tab, &menu, shown, sel!(ideAgentPickModel:), index_tag(n));
            entry.setToolTip(Some(&ns(description)));
            if Some(n) == checked {
                entry.setState(objc2_app_kit::NSControlStateValueOn);
            }
        }
        menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
        let heading = menu_item(tab, &menu, t("Denktiefe"), sel!(ideAgentPickEffort:), -1);
        heading.setEnabled(false);
        let driven = tab.is_driven();
        for (n, level) in efforts.iter().enumerate() {
            let entry = menu_item(tab, &menu, &effort_name(level), sel!(ideAgentPickEffort:), index_tag(n));
            entry.setEnabled(!driven);
            if Some(level) == effort.as_ref() {
                entry.setState(objc2_app_kit::NSControlStateValueOn);
            }
        }
        {
            let mut offered = self.offered.borrow_mut();
            offered.models = models.into_iter().map(|(v, _, _)| v).collect();
            offered.efforts = efforts;
        }
        menu
    }

    pub(crate) fn pick_model(&self, tab: &AgentTab, index: usize) {
        if tab.identity.agent().is_acp() {
            return self.acp_pick_model(tab, index);
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return crate::own::own_pick_model(tab, index);
        }
        let Some(model) = self.offered.borrow().models.get(index).cloned() else {
            return;
        };
        tab.state.borrow().source().set_model(&model);
        tab.state.borrow_mut().pick_model(model.clone());
        if !tab.is_driven() {
            asked(tab, Setting::Model, &model, &model);
        }
        tab.refresh_composer();
    }

    pub(crate) fn pick_effort(&self, tab: &AgentTab, index: usize) {
        if tab.is_driven() {
            return;
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return crate::own::own_pick_effort(tab, index);
        }
        let Some(level) = self.offered.borrow().efforts.get(index).cloned() else {
            return;
        };
        tab.state.borrow().source().set_effort(&level);
        tab.state.borrow_mut().pick_effort(level.clone());
        asked(tab, Setting::Effort, &level, &level);
        tab.refresh_composer();
    }

    /// The mode pill: how freely Claude may use tools.
    pub(crate) fn mode(&self, tab: &AgentTab, view: &NSView) {
        pop_up(&self.mode_items(tab), view);
    }

    /// The mode pill's menu, without showing it.
    pub(super) fn mode_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        if tab.identity.agent().is_acp() {
            return self.acp_mode_items(tab);
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return crate::own::own_mode_items(tab);
        }
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let current = tab.state.borrow().mode_id();
        for (n, (id, title, symbol)) in modes().iter().enumerate() {
            let entry = menu_item(tab, &menu, title, sel!(ideAgentPickMode:), index_tag(n));
            entry.setImage(ide_ui_common::util::symbol(symbol, title).as_deref());
            if *id == super::plan_plus::PLAN_PLUS {
                entry.setToolTip(Some(&ns(t(
                    "Plant ohne Rückfragen; den Plan gibst du frei, danach geht es mit „Umgehen“ weiter",
                ))));
            }
            if *id == current {
                entry.setState(objc2_app_kit::NSControlStateValueOn);
            }
        }
        self.offered.borrow_mut().modes = modes().iter().map(|(id, _, _)| (*id).to_string()).collect();
        menu
    }

    pub(crate) fn pick_mode(&self, tab: &AgentTab, index: usize) {
        self.pick_mode_from(tab, index, true);
    }

    /// Picks mode `index` of the pill's menu as a click does; `alert` has a refusal of the CLI shown on this Mac, which
    /// a pick from the iPhone leaves to the thread's state (E400).
    pub(crate) fn pick_mode_from(&self, tab: &AgentTab, index: usize, alert: bool) {
        if tab.identity.agent().is_acp() {
            return self.acp_pick_mode(tab, index);
        }
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            return crate::own::own_pick_mode(tab, index);
        }
        if tab.is_driven() {
            return;
        }
        let Some(mode) = self.offered.borrow().modes.get(index).cloned() else {
            return;
        };
        let wire = super::plan_plus::wire(&mode);
        self.switch_mode(tab, wire, alert);
        tab.state.borrow_mut().pick_mode(mode.clone());
        asked(tab, Setting::Mode, wire, &mode);
        tab.refresh_composer();
    }

    /// Asks the session to run in `mode`, as the CLI names it; `alert` shows a refusal.
    pub(super) fn switch_mode(&self, tab: &AgentTab, mode: &str, alert: bool) {
        let back = TabRef::of(tab);
        tab.state.borrow().source().set_mode(mode, move |why| {
            ide_ui_common::util::main_soon(move || {
                if let Some(tab) = back.get() {
                    tab.menus.mode_refused(&tab, &why, alert);
                }
            });
        });
    }

    /// The CLI kept its mode instead of the one picked: the composer shows the mode it runs in, the next sessions start
    /// with that one, and an alert gives the CLI's reason.
    pub(super) fn mode_refused(&self, tab: &AgentTab, why: &str, alert: bool) {
        let now = match tab.state.borrow().thread().mode() {
            None | Some("manual") => "default".to_string(),
            Some(mode) => mode.to_string(),
        };
        super::choices::remember(tab.identity.agent().id(), |choice| choice.mode = Some(now.clone()));
        tab.state.borrow_mut().refuse(Setting::Mode);
        tab.state.borrow_mut().pick_mode(now);
        tab.refresh_composer();
        crate::host::host().thread_changed(tab);
        if alert {
            ide_ui_common::alert::warn(tab.mtm, t("Freigabemodus nicht gewechselt"), why);
        }
    }

    /// The clock: sessions of this folder from the index and, experimentally, from the CLI's own transcripts.
    pub(crate) fn history(&self, tab: &AgentTab, view: &NSView) {
        pop_up(&self.history_items(tab), view);
    }

    /// The clock's menu, without showing it.
    pub(super) fn history_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let past = (tab.agents())
            .map(|state| crate::agent_panel::past_sessions_cached(&state, tab.cwd(), 20))
            .unwrap_or_default();
        if past.is_empty() {
            let none = menu_item(tab, &menu, t("Keine früheren Sitzungen"), sel!(ideAgentOpenPast:), -1);
            none.setEnabled(false);
        }
        for (n, (resume, when)) in past.iter().enumerate() {
            let title = resume.title.clone().unwrap_or_else(|| resume.session.clone());
            let entry = menu_item(
                tab,
                &menu,
                &tf("{} · {}", &[&format::first_line(&title, 60), &format::age(*when)]),
                sel!(ideAgentOpenPast:),
                index_tag(n),
            );
            entry.setToolTip(Some(&ns(&title)));
        }
        self.offered.borrow_mut().past = past.into_iter().map(|(r, _)| r).collect();
        menu
    }

    pub(crate) fn open_past(&self, tab: &AgentTab, index: usize) {
        let Some(resume) = self.offered.borrow().past.get(index).cloned() else {
            return;
        };
        if let Some(controller) = tab.controller() {
            let agent = resume.agent.as_deref().map_or(Agent::Claude, Agent::of_thread);
            super::open_agent(&controller, agent, Some(resume));
        }
    }

    /// What the phone offers while the session is connected: its page and its end.
    pub(super) fn remote_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        if tab.codex_remote.session(tab).is_some() {
            return tab.codex_remote.items(tab);
        }
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let action = sel!(ideAgentRemoteControlAction:);
        menu_item(tab, &menu, t("Im Browser öffnen"), action, REMOTE_OPEN);
        menu_item(tab, &menu, t("Link kopieren"), action, REMOTE_COPY);
        menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
        menu_item(tab, &menu, t("Remote Control beenden"), action, REMOTE_END);
        menu
    }

    /// An item of the Remote Control menu.
    pub(crate) fn remote_action(&self, tab: &AgentTab, action: isize) {
        if let Some(session) = tab.codex_remote.session(tab) {
            tab.codex_remote.action(tab, &session, action);
            return;
        }
        let Some(session) = tab.session() else { return };
        let RemoteControl::Connected(url) = session.remote_control() else {
            return;
        };
        match action {
            REMOTE_OPEN => {
                if let Some(url) = NSURL::URLWithString(&ns(&url)) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            }
            REMOTE_COPY => copy_text(&url),
            REMOTE_END => self.set_remote_control(tab, &session, false),
            _ => {}
        }
    }

    /// Connects or disconnects, and keeps the choice for when the thread's session starts again.
    pub(crate) fn set_remote_control(&self, tab: &AgentTab, session: &Handle, on: bool) {
        tab.state.borrow_mut().set_remote(on);
        crate::choices::remember(tab.identity.agent().id(), |choice| choice.remote = Some(on));
        session.set_remote_control(on);
    }

    /// The menu of the model pill: the agent's models, grouped as it groups them, and how much it thinks.
    pub(super) fn acp_model_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
        let mut offered = Vec::new();
        for option in [caps.model(), caps.thought_level()].into_iter().flatten() {
            if !offered.is_empty() {
                menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
            }
            let heading = menu_item(
                tab,
                &menu,
                &ide_session::words::heading(option),
                sel!(ideAgentPickModel:),
                -1,
            );
            heading.setEnabled(false);
            let OptionValue::Select { current, choices } = &option.value else {
                continue;
            };
            let mut group = None;
            for choice in choices {
                if choice.group != group
                    && let Some(name) = &choice.group
                {
                    let label = menu_item(tab, &menu, name, sel!(ideAgentPickModel:), -1);
                    label.setEnabled(false);
                }
                group.clone_from(&choice.group);
                let tag = isize::try_from(offered.len()).unwrap_or(-1);
                let name = ide_session::words::choice(option, &choice.value, &choice.name);
                let entry = menu_item(tab, &menu, &name, sel!(ideAgentPickModel:), tag);
                if let Some(description) = &choice.description {
                    entry.setToolTip(Some(&ns(description)));
                }
                if choice.value == *current {
                    entry.setState(objc2_app_kit::NSControlStateValueOn);
                }
                offered.push(format!("{}\u{1f}{}", option.id, choice.value));
            }
        }
        self.offered.borrow_mut().models = offered;
        menu
    }

    pub(super) fn acp_pick_model(&self, tab: &AgentTab, index: usize) {
        let Some(picked) = self.offered.borrow().models.get(index).cloned() else {
            return;
        };
        let Some((option, value)) = picked.split_once('\u{1f}') else {
            return;
        };
        crate::acp::acp_set_option(tab, option, value);
    }

    /// The menu of the mode pill: the agent's modes.
    pub(super) fn acp_mode_items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
        let agent = tab.identity.agent().id().to_string();
        for (n, mode) in caps.modes.iter().enumerate() {
            let own = ide_session::words::mode(&agent, &mode.id);
            let name = own.map_or_else(|| mode.name.clone(), |(name, _)| name.to_string());
            let entry = menu_item(
                tab,
                &menu,
                &name,
                sel!(ideAgentPickMode:),
                isize::try_from(n).unwrap_or(-1),
            );
            if let Some(description) = own
                .map(|(_, words)| words.to_string())
                .or_else(|| mode.description.clone())
            {
                entry.setToolTip(Some(&ns(&description)));
            }
            if caps.mode.as_ref() == Some(&mode.id) {
                entry.setState(objc2_app_kit::NSControlStateValueOn);
            }
        }
        self.offered.borrow_mut().modes = caps.modes.iter().map(|m| m.id.clone()).collect();
        menu
    }

    pub(super) fn acp_pick_mode(&self, tab: &AgentTab, index: usize) {
        let Some(mode) = self.offered.borrow().modes.get(index).cloned() else {
            return;
        };
        crate::acp::acp_set_mode(tab, mode);
    }

    /// The commands the agent offers, for the slash menu.
    pub(super) fn acp_commands(&self, tab: &AgentTab) -> Vec<(String, String)> {
        tab.state
            .borrow()
            .acp_caps()
            .map(|caps| {
                caps.commands
                    .iter()
                    .map(|c| (c.name.clone(), c.description.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The place among the menu's `values` of the model `current` the session runs: the CLI offers aliases such as `opus`
/// and reports the model behind one, such as `claude-opus-5-6`; a model none names is the one `default` stands for.
fn running_choice(values: &[&str], current: &str) -> Option<usize> {
    let at = |wanted: &dyn Fn(&str) -> bool| values.iter().position(|value| wanted(value));
    let bare = |name: &str| name.split('[').next().unwrap_or_default().to_string();
    let long = |name: &str| name.contains("[1m]");
    let family = |value: &str| bare(current).split('-').any(|part| part == bare(value));
    at(&|value| value == current)
        .or_else(|| at(&|value| family(value) && long(value) == long(current)))
        .or_else(|| at(&|value| family(value)))
        .or_else(|| at(&|value| value == "default"))
}

#[cfg(test)]
mod tests {
    use super::running_choice;

    #[test]
    fn the_menu_marks_the_alias_behind_which_the_running_model_stands() {
        let values = ["default", "opus", "opus[1m]", "sonnet", "claude-haiku-5-5"];
        assert_eq!(running_choice(&values, "sonnet"), Some(3));
        assert_eq!(running_choice(&values, "claude-opus-5-6"), Some(1));
        assert_eq!(running_choice(&values, "claude-opus-5-6[1m]"), Some(2));
        assert_eq!(running_choice(&values, "claude-haiku-5-5"), Some(4));
        assert_eq!(running_choice(&["default", "sonnet"], "claude-opus-5-6"), Some(0));
        assert_eq!(running_choice(&["sonnet"], "claude-opus-5-6"), None);
    }
}
