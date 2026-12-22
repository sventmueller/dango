//! AI tabs with the app's own agent (E6): starting its session, or continuing a stored one, with the endpoint and
//! model chosen; the composer's pills for model and effort, for the profile and approval mode (E27) and for the
//! sandbox (E19); and answering its permission requests.

use ide_agent::{Approval, Profile};
use ide_core::explain::Explained;
use ide_git::Git;
use ide_session::{AgentPath, Launch, LaunchError, UserChoices};
use ide_thread::{Change, EntryKind, PermissionOption, RequestState};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSControlStateValueOn, NSMenu};
use splat_i18n::{t, tf};

use super::cards::request::ALLOW_ALWAYS;
use super::driven::Driven;
use super::model::settings::Setting;
use super::source::Problem;
use super::tab::AgentTab;
use crate::own_agent::{self, ModelChoice};
use ide_ui_common::util::{item, main_soon, ns, separator};

/// The mode menu's entry that takes back what the user granted the thread beyond its sandbox (E359).
const REVOKE: &str = "revoke-grants";

/// How many models of one endpoint the "+" menu lists.
const MENU_MODELS: usize = 12;

/// What a session of the own agent starts with: its configuration and the conversation its store kept.
type Prepared = (ide_agent::Config, Option<ide_agent::store::Stored>);

/// The endpoints the "+" menu offers, each that can be asked with its models as last loaded, else the model it
/// starts with, and the model ticked as the default for new threads.
fn offers() -> Vec<(ide_agent::Endpoint, Vec<String>, Option<String>)> {
    let default = own_agent::default_choice();
    own_agent::endpoints()
        .into_iter()
        .filter(own_agent::usable)
        .filter_map(|endpoint| {
            let chosen = default
                .as_ref()
                .filter(|c| c.endpoint == endpoint.id)
                .map(|c| c.model.clone());
            let mut models: Vec<String> = own_agent::models(&endpoint.id)
                .into_iter()
                .map(|m| m.id)
                .take(MENU_MODELS)
                .collect();
            if models.is_empty() {
                models.extend(endpoint.kind.default_model().map(str::to_string));
            }
            if let Some(model) = chosen.as_ref().filter(|m| !models.contains(m)) {
                models.insert(0, model.clone());
            }
            (!models.is_empty()).then_some((endpoint, models, chosen))
        })
        .collect()
}

/// Whether the own agent is set up: an endpoint can be asked and has a model to pick.
pub(crate) fn set_up() -> bool {
    !offers().is_empty()
}

/// Fills the "+" menu's submenu of the own agent: each endpoint it offers with its models, the default for new
/// threads ticked; then the way to the settings.
pub fn fill_menu(mtm: MainThreadMarker, menu: &NSMenu) {
    menu.removeAllItems();
    menu.setAutoenablesItems(false);
    let offers = offers();
    for (endpoint, models, chosen) in &offers {
        let heading = item(mtm, &endpoint.name, None, "");
        heading.setEnabled(false);
        menu.addItem(&heading);
        for model in models {
            let entry = item(mtm, model, Some(objc2::sel!(ideNewOwnThread:)), "");
            entry.setIndentationLevel(1);
            // SAFETY: A menu item can represent an object of any type.
            unsafe { entry.setRepresentedObject(Some(&ns(&format!("{}\u{1f}{model}", endpoint.id)))) };
            if chosen.as_deref() == Some(model.as_str()) {
                entry.setState(NSControlStateValueOn);
            }
            menu.addItem(&entry);
        }
    }
    if offers.is_empty() {
        let none = item(mtm, t("Noch kein Anbieter eingerichtet"), None, "");
        none.setEnabled(false);
        menu.addItem(&none);
    }
    menu.addItem(&separator(mtm));
    menu.addItem(&item(
        mtm,
        t("Anbieter und Modelle …"),
        Some(objc2::sel!(ideOpenAgentSettings:)),
        "",
    ));
}

/// The endpoint and model a menu entry of `fill_menu` stands for.
pub fn menu_choice(represented: &str) -> Option<ModelChoice> {
    let (endpoint, model) = represented.split_once('\u{1f}')?;
    Some(ModelChoice {
        endpoint: endpoint.to_string(),
        model: model.to_string(),
    })
}

/// The approval modes, with their names and symbols.
fn approvals() -> [(Approval, &'static str, &'static str); 3] {
    [
        (Approval::Manual, t("Manuell"), "hand.raised"),
        (Approval::Edits, t("Änderungen erlauben"), "pencil"),
        (Approval::All, t("Alles erlauben"), "bolt"),
    ]
}

/// What the sandbox limits for the own agent.
fn sandbox_effect() -> String {
    t("Dateien, Webabrufe und Befehle bleiben im Projekt und den erlaubten Ordnern, ohne Netzwerk").to_string()
}

/// Starts the session on a thread of its own, as it waits for the login shell's environment and reads a stored
/// conversation: anew, or from the store when the thread is opened again. The model is the tab's choice, the
/// stored thread's, else the default for new threads.
pub(crate) fn start_own(tab: &AgentTab, cancel: ide_core::Cancel) {
    let chosen = tab
        .state
        .borrow()
        .own_choice()
        .cloned()
        .or_else(|| picked_model(tab.agent.id()));
    let (key, cwd, thread_id) = (tab.key, tab.cwd.clone(), tab.thread_id.clone());
    let sandbox = tab.state.borrow().sandbox();
    let diagnostics = crate::host::host().agent_diagnostics(&cwd);
    let language = MainThreadMarker::new().and_then(|mtm| crate::host::host().agent_language(&cwd, mtm));
    if let Err(why) = ide_ui_common::util::spawn("own-agent-start", move || {
        let store = own_agent::store_path(&thread_id);
        let stored = store.exists().then(|| ide_agent::store::load(&store));
        let choice = chosen
            .or_else(|| {
                let stored = stored.as_ref()?.as_ref().ok()?;
                (!stored.model.is_empty()).then(|| ModelChoice {
                    endpoint: stored.endpoint.clone(),
                    model: stored.model.clone(),
                })
            })
            .or_else(own_agent::default_choice);
        let prepared = choice.clone().map(|choice| {
            let mut config = own_agent::config(thread_id, &cwd, &choice, sandbox, diagnostics, Some(&cancel))?;
            config.workspace = (config.workspace).with_buffers(std::sync::Arc::new(own_agent::EditorBuffers));
            if let Some(language) = language {
                config.workspace = config.workspace.with_language(language);
            }
            let stored = stored.transpose().map_err(|e| Explained(own_agent::load_error(&e)))?;
            Ok((config, stored))
        });
        if cancel.is_cancelled() {
            return;
        }
        let git = crate::host::host().git();
        main_soon(move || {
            if let Some(tab) = super::get(key) {
                crate::own::launch_own(&tab, choice, prepared, git);
            }
        });
    }) {
        tab.start_failed(Problem::Start(why.0));
    }
}

/// Starts the session `prepared` describes in the app's registry: its configuration, and the conversation its
/// store kept, which it continues; the registry takes the checkpoint before each message with `git` (I6).
pub(crate) fn launch_own(
    tab: &AgentTab,
    choice: Option<ModelChoice>,
    prepared: Option<Result<Prepared, Explained>>,
    git: Option<Git>,
) {
    let (config, stored) = match prepared {
        Some(Ok(prepared)) => prepared,
        Some(Err(Explained(why))) => {
            return tab.start_failed(Problem::Start(why));
        }
        None => {
            return tab.start_failed(Problem::NoModel);
        }
    };
    let Some(sessions) = tab.launcher.sessions().cloned() else {
        return tab.start_failed(Problem::Start(String::new()));
    };
    let path = match stored {
        Some(stored) => AgentPath::OwnStored(Box::new(config), Box::new(stored)),
        None => AgentPath::Own(Box::new(config)),
    };
    let thread = ide_thread::Thread::new(tab.thread_id.clone(), tab.agent.id(), &tab.cwd);
    let mut launch = Launch::new(path, &tab.cwd, Vec::new(), UserChoices::default());
    launch.thread = Some(thread);
    launch.git = git;
    let (driven, first) = match Driven::start(&sessions, launch) {
        Ok(started) => started,
        Err(LaunchError::Start(why)) => return tab.start_failed(Problem::Start(why)),
        Err(other) => return tab.start_failed(Problem::Start(other.to_string())),
    };
    if let Some(session) = driven.own_agent() {
        apply_choice(&session, &super::choices::of(tab.agent.id()));
    }
    let snapshot = first.map(|batch| batch.thread);
    tab.state.borrow_mut().pick_own(choice);
    tab.launcher.run(tab, driven);
    if let Some(snapshot) = snapshot {
        tab.absorb(snapshot, &[Change::Cleared]);
    }
}

/// The pills, the placeholder and the send button, as the state is.
pub(crate) fn refresh_own_composer(tab: &AgentTab) {
    crate::own::refresh_own_pills(tab);
    let state = tab.state.borrow();
    let placeholder = if state.is_sending() {
        t("Sicherungspunkt wird angelegt …").to_string()
    } else {
        t("⌘Esc zum Fokussieren oder Verlassen").to_string()
    };
    tab.composer.set_placeholder(&placeholder);
    drop(state);
    tab.refresh_send(&tab.composer.text());
}

/// The model, mode and sandbox pills, and the warning of a thread that allows everything without a sandbox.
pub(crate) fn refresh_own_pills(tab: &AgentTab) {
    let state = tab.state.borrow();
    let model = state
        .thread()
        .model()
        .map(str::to_string)
        .or_else(|| state.own_choice().map(|c| c.model.clone()))
        .unwrap_or_else(|| t("Kein Modell").to_string());
    let pill = match state.thread().effort() {
        Some(effort) => tf("{} · {}", &[&model, effort]),
        None => model,
    };
    tab.composer.model.setTitle(&ns(&pill));
    tab.composer.model.setEnabled(true);
    let policy = state.source().own_agent().and_then(|session| session.policy());
    let (profile, approval) = policy
        .as_ref()
        .map_or((Profile::Write, Approval::Manual), |p| (p.profile, p.approval));
    let (title, symbol) = if profile == Profile::Ask {
        (t("Nur fragen").to_string(), "eye")
    } else {
        approvals()
            .iter()
            .find(|(a, _, _)| *a == approval)
            .map_or((t("Manuell").to_string(), "hand.raised"), |(_, name, symbol)| {
                ((*name).to_string(), *symbol)
            })
    };
    tab.composer.mode.setTitle(&ns(&title));
    tab.composer.mode.setEnabled(true);
    tab.composer
        .mode
        .setImage(ide_ui_common::util::symbol(symbol, &title).as_deref());
    let (symbol, tint, tip) = if state.sandbox() {
        (
            "checkmark.shield.fill",
            NSColor::systemGreenColor(),
            tf("Sandbox an: {}", &[&sandbox_effect()]),
        )
    } else {
        (
            "shield.slash",
            NSColor::secondaryLabelColor(),
            tf("Sandbox aus; eingeschaltet gilt: {}", &[&sandbox_effect()]),
        )
    };
    tab.composer.sandbox.setEnabled(true);
    tab.composer
        .sandbox
        .setImage(ide_ui_common::util::symbol(symbol, &tip).as_deref());
    tab.composer.sandbox.setContentTintColor(Some(&tint));
    tab.composer.sandbox.setToolTip(Some(&ns(&tip)));
}

/// The model pill's menu: the endpoint's models as last loaded, then the effort levels.
pub(crate) fn own_model_items(tab: &AgentTab) -> Retained<NSMenu> {
    let menu = NSMenu::new(tab.mtm);
    menu.setAutoenablesItems(false);
    let choice = tab.state.borrow().own_choice().cloned();
    let mut offered = Vec::new();
    for endpoint in own_agent::endpoints().into_iter().filter(own_agent::usable) {
        let models = own_agent::models(&endpoint.id);
        let current = choice
            .as_ref()
            .filter(|c| c.endpoint == endpoint.id)
            .map(|c| c.model.clone());
        let shown: Vec<String> = if models.is_empty() {
            current.clone().into_iter().collect()
        } else {
            models.iter().map(|m| m.id.clone()).collect()
        };
        if shown.is_empty() {
            continue;
        }
        let heading = crate::menus::menu_item(tab, &menu, &endpoint.name, sel_pick_model(), -1);
        heading.setEnabled(false);
        for model in shown {
            let tag = isize::try_from(offered.len()).unwrap_or(-1);
            let entry = crate::menus::menu_item(tab, &menu, &model, sel_pick_model(), tag);
            if current.as_deref() == Some(model.as_str()) {
                entry.setState(objc2_app_kit::NSControlStateValueOn);
            }
            offered.push(format!("{}\u{1f}{model}", endpoint.id));
        }
        menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
    }
    let effort = tab.state.borrow().thread().effort().map(str::to_string);
    let heading = crate::menus::menu_item(tab, &menu, t("Denktiefe"), sel_pick_effort(), -1);
    heading.setEnabled(false);
    let mut efforts = vec![String::new()];
    efforts.extend(own_agent::EFFORTS.iter().map(|e| (*e).to_string()));
    for (n, level) in efforts.iter().enumerate() {
        let title = if level.is_empty() {
            t("Wie der Anbieter")
        } else {
            level.as_str()
        };
        let entry = crate::menus::menu_item(tab, &menu, title, sel_pick_effort(), isize::try_from(n).unwrap_or(-1));
        if effort.as_deref().unwrap_or("") == level {
            entry.setState(objc2_app_kit::NSControlStateValueOn);
        }
    }
    {
        let mut menus = tab.menus.offered_mut();
        menus.models = offered;
        menus.efforts = efforts;
    }
    menu
}

pub(crate) fn own_pick_model(tab: &AgentTab, index: usize) {
    let Some(picked) = tab.menus.offered().models.get(index).cloned() else {
        return;
    };
    let Some((endpoint, model)) = picked.split_once('\u{1f}') else {
        return;
    };
    let choice = ModelChoice {
        endpoint: endpoint.to_string(),
        model: model.to_string(),
    };
    let same_endpoint = tab
        .state
        .borrow()
        .own_choice()
        .is_some_and(|c| c.endpoint == choice.endpoint);
    tab.state.borrow_mut().pick_own(Some(choice.clone()));
    // Kept for the next sessions once the session reports the model (E431).
    crate::menus::asked(tab, Setting::Model, model, &picked);
    let session = tab.state.borrow().source().own_agent();
    match session {
        Some(session) if same_endpoint => {
            let listed = own_agent::models(endpoint).into_iter().find(|m| m.id == model);
            session.set_model(
                model,
                listed.as_ref().and_then(|m| m.price),
                listed.and_then(|m| m.context),
            );
            tab.refresh_composer();
        }
        _ => crate::own::restart_own(tab),
    }
}

pub(crate) fn own_pick_effort(tab: &AgentTab, index: usize) {
    let Some(level) = tab.menus.offered().efforts.get(index).cloned() else {
        return;
    };
    if let Some(session) = tab.state.borrow().source().own_agent() {
        session.set_effort(Some(level.as_str()).filter(|l| !l.is_empty()));
    }
    crate::menus::asked(tab, Setting::Effort, &level, &level);
    tab.refresh_composer();
}

/// Starts the session again, as another endpoint or the sandbox needs; the conversation goes on from its store.
pub(crate) fn restart_own(tab: &AgentTab) {
    if tab.state.borrow().status() != ide_thread::Status::Idle {
        return;
    }
    let source = tab.state.borrow_mut().end();
    source.end();
    tab.launcher.start(tab);
}

/// The pill's profiles and approvals as modes in two sections; the approvals can be picked only while it writes.
pub(crate) fn own_modes(tab: &AgentTab) -> Vec<ide_session::modes::Mode> {
    let policy = tab
        .state
        .borrow()
        .source()
        .own_agent()
        .and_then(|session| session.policy());
    let (profile, approval) = policy.map_or((Profile::Write, Approval::Manual), |p| (p.profile, p.approval));
    let mode = |id: &str, label: &str, symbol, section, checked, enabled| ide_session::modes::Mode {
        id: id.to_owned(),
        label: label.to_owned(),
        symbol: Some(symbol),
        section,
        checked,
        enabled,
    };
    let mut modes = vec![
        mode("ask", t("Nur fragen"), "eye", 0, profile == Profile::Ask, true),
        mode(
            "write",
            t("Schreiben"),
            "square.and.pencil",
            0,
            profile == Profile::Write,
            true,
        ),
    ];
    for (item, title, symbol) in approvals() {
        let id = ide_agent::session::mode_id(item);
        modes.push(mode(id, title, symbol, 1, item == approval, profile == Profile::Write));
    }
    modes
}

/// The mode pill's menu: the profile, then how much runs without asking.
pub(crate) fn own_mode_items(tab: &AgentTab) -> Retained<NSMenu> {
    let menu = NSMenu::new(tab.mtm);
    menu.setAutoenablesItems(false);
    let policy = tab
        .state
        .borrow()
        .source()
        .own_agent()
        .and_then(|session| session.policy());
    let granted = policy.as_ref().is_some_and(|p| !p.grants.is_empty());
    let (profile, approval) = policy.map_or((Profile::Write, Approval::Manual), |p| (p.profile, p.approval));
    let mut modes = Vec::new();
    for (n, (item, title, symbol)) in [
        (Profile::Ask, t("Nur fragen"), "eye"),
        (Profile::Write, t("Schreiben"), "square.and.pencil"),
    ]
    .into_iter()
    .enumerate()
    {
        let entry = crate::menus::menu_item(tab, &menu, title, sel_pick_mode(), isize::try_from(n).unwrap_or(-1));
        entry.setImage(ide_ui_common::util::symbol(symbol, title).as_deref());
        if item == profile {
            entry.setState(objc2_app_kit::NSControlStateValueOn);
        }
        modes.push(if item == Profile::Ask { "ask" } else { "write" }.to_string());
    }
    menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
    for (item, title, symbol) in approvals() {
        let entry = crate::menus::menu_item(
            tab,
            &menu,
            title,
            sel_pick_mode(),
            isize::try_from(modes.len()).unwrap_or(-1),
        );
        entry.setImage(ide_ui_common::util::symbol(symbol, title).as_deref());
        entry.setEnabled(profile == Profile::Write);
        if item == approval {
            entry.setState(objc2_app_kit::NSControlStateValueOn);
        }
        modes.push(ide_agent::session::mode_id(item).to_string());
    }
    if granted {
        menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
        let title = t("Lockerungen der Sandbox für diesen Thread widerrufen");
        let tag = isize::try_from(modes.len()).unwrap_or(-1);
        crate::menus::menu_item(tab, &menu, title, sel_pick_mode(), tag);
        modes.push(REVOKE.to_string());
    }
    tab.menus.offered_mut().modes = modes;
    menu
}

pub(crate) fn own_pick_mode(tab: &AgentTab, index: usize) {
    let Some(mode) = tab.menus.offered().modes.get(index).cloned() else {
        return;
    };
    if let Some(session) = tab.state.borrow().source().own_agent() {
        if mode == REVOKE {
            session.revoke_grants();
            return;
        }
        match mode.as_str() {
            "ask" => session.set_profile(Profile::Ask),
            "write" => session.set_profile(Profile::Write),
            "edits" => session.set_approval(Approval::Edits),
            "all" => session.set_approval(Approval::All),
            _ => session.set_approval(Approval::Manual),
        }
        if let Some(policy) = session.policy() {
            super::choices::remember(tab.agent.id(), |choice| {
                choice.mode = Some(mode_of(policy.profile, policy.approval));
            });
        }
    }
    tab.refresh_composer();
}

/// The sandbox switch: it takes effect with the next tool call, also in a running turn.
pub(crate) fn own_toggle_sandbox(tab: &AgentTab) {
    let on = tab.state.borrow_mut().toggle_sandbox();
    if let Some(session) = tab.state.borrow().source().own_agent() {
        session.set_sandbox(on);
    }
    tab.refresh_composer();
}

/// Answers permission request `id`: allowing once, allowing always with the rule it offers, or refusing.
pub(crate) fn own_permission(tab: &AgentTab, id: u64, what: u8) -> Result<(), crate::steer::Refused> {
    use crate::steer::Refused;
    let entry = tab.entry(id).ok_or(Refused::NotWaiting)?;
    let EntryKind::PermissionRequest(request) = &entry.kind else {
        return Err(Refused::Unfit);
    };
    if request.state != RequestState::Pending {
        return Err(Refused::NotWaiting);
    }
    let option = match what {
        ALLOW_ALWAYS => {
            (request.options.iter()).position(|option| matches!(option, PermissionOption::AllowAlways { .. }))
        }
        _ => crate::requests::option_of(&request.options, what),
    };
    // Without the option the session would hear a dismissal, which ends the turn (E284).
    let option = option.ok_or(Refused::Unfit)?;
    let session = tab.state.borrow().source().tab_session().cloned();
    let driven = session.ok_or(Refused::NotWaiting)?;
    driven
        .answer_option(&request.request_id, Some(option))
        .map_err(|error| {
            ide_ui_common::diag::report("answering a permission request", &error);
            Refused::Failed
        })
}

fn sel_pick_model() -> objc2::runtime::Sel {
    objc2::sel!(ideAgentPickModel:)
}

fn sel_pick_effort() -> objc2::runtime::Sel {
    objc2::sel!(ideAgentPickEffort:)
}

fn sel_pick_mode() -> objc2::runtime::Sel {
    objc2::sel!(ideAgentPickMode:)
}

/// The model the user picked last for the own agent, while its service is still set up.
fn picked_model(agent: &str) -> Option<ModelChoice> {
    let picked = super::choices::of(agent).model?;
    let (endpoint, model) = picked.split_once('\u{1f}')?;
    own_agent::endpoint(endpoint)?;
    Some(ModelChoice {
        endpoint: endpoint.to_string(),
        model: model.to_string(),
    })
}

/// A profile and an approval mode as one remembered mode, such as `write all`.
fn mode_of(profile: Profile, approval: Approval) -> String {
    let profile = if profile == Profile::Ask { "ask" } else { "write" };
    format!("{profile} {}", ide_agent::session::mode_id(approval))
}

/// Puts a new session on the reasoning effort and mode the user picked last for the own agent.
fn apply_choice(session: &crate::driven::OwnAgent, choice: &crate::AgentChoice) {
    if let Some(effort) = &choice.effort {
        session.set_effort(Some(effort.as_str()));
    }
    let Some((profile, approval)) = choice.mode.as_deref().and_then(|mode| mode.split_once(' ')) else {
        return;
    };
    session.set_profile(if profile == "ask" { Profile::Ask } else { Profile::Write });
    session.set_approval(match approval {
        "edits" => Approval::Edits,
        "all" => Approval::All,
        _ => Approval::Manual,
    });
}
