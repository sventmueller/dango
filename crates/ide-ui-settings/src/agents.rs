//! The Agents tab of the settings (E5, E58): every agent a thread can run and whether this Mac has it — Claude
//! through its own program, the own agent, the ACP presets with their adapters, agents installed from the registry —
//! with the ways to install, update or go back; and the ACP registry, fetched only when the user asks, in a window of
//! its own with each entry installable on the user's word.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_acp::Installs;
use ide_acp::install::Plan;
use ide_acp::register::{PRESETS, Register};
use ide_net::Http;
use ide_ui_agent::Agent;
use ide_ui_common::alert::Alert;
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::style::space;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSColor, NSControlSize, NSLayoutAttribute, NSStackView, NSSwitch, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::state::{AGENT_TAB, State};
use crate::writer::{self, WriterShown};
use ide_ui_common::util::{activate, fixed_size, guarded, label, main_on_run_loop, main_soon, ns, set_action};

use super::form::{self, WIDTH};
use found::Found;
use register_window::{refresh_register, show_register};
use states::{claude_state, fallback_states, preset_state, register_state, unknown_state};

mod accounts;
mod app_tools;
mod found;
mod offers;
mod register_window;
mod removal;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
mod states;
#[cfg(test)]
mod tests;

/// The room inside a group's line, at its sides and above and below it.
const PADDING: f64 = 12.0;
const INSET: f64 = 9.0;

/// The width of the dot before an agent's name.
const MARK: f64 = 16.0;

/// A button of a line: its title, its action and its tag.
type Action = (String, Sel, isize);

/// How far an agent is from starting, as the dot before its name shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Ready,
    /// Part of it is there, such as a program too old to run.
    Partial,
    Absent,
    /// Something runs that changes the state: an installation, or the login shell still being read.
    Busy,
    /// No state of its own; the dot's room stays so the names line up.
    Blank,
}

pub(crate) struct AgentsIvars {
    /// The agents' lines, and the registry's line in a group of its own.
    agents: OnceCell<Retained<NSStackView>>,
    /// The lines of the ways over ACP that stand in for an agent's own protocol.
    fallbacks: OnceCell<Retained<NSStackView>>,
    register: OnceCell<Retained<NSStackView>>,
    /// Whether a thread waits for the login shell's environment, which the states need.
    waiting: Cell<bool>,
    /// What the disk said last of the agents this Mac has.
    found: RefCell<Found>,
    /// Counts the looks at the disk, so that only the latest one's answer shows.
    looks: Cell<u64>,
    /// The switches that say whether new tabs offer an agent, each with the agent's id; their tags count them.
    offers: RefCell<Vec<(String, Retained<NSSwitch>)>>,
    app_tools: RefCell<Option<app_tools::Views>>,
    rules: Retained<super::stored_rules::StoredRules>,
    pub(crate) rewriting: WriterShown,
    state: Weak<State>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AgentsSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentsSettings"]
    #[ivars = AgentsIvars]
    pub(crate) struct AgentsSettings;

    unsafe impl NSObjectProtocol for AgentsSettings {}

    impl AgentsSettings {
        #[unsafe(method(ideAgentsAccountsToggled:))]
        fn accounts_toggled(&self, sender: Option<&AnyObject>) {
            guarded((), || accounts::toggled(sender));
        }

        #[unsafe(method(ideAgentsToolsToggled:))]
        fn app_tools_toggled(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tag) = build::place_of(sender) {
                    app_tools::toggled(tag, sender);
                }
                if let Some(state) = self.state() {
                    self.show_app_tools(&state);
                }
            });
        }

        #[unsafe(method(ideAgentsToolsForget:))]
        fn forget_permits(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                crate::host::host().forget_agent_permits();
            });
        }

        #[unsafe(method(ideAgentsOfferToggled:))]
        fn offer_toggled(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let id = build::place_of(sender)
                    .and_then(|n| self.ivars().offers.borrow().get(n).map(|(id, _)| id.clone()));
                if let Some(id) = id {
                    offers::toggled(&id, form::is_on(sender));
                }
                self.show_offers();
            });
        }

        #[unsafe(method(ideAgentsInstall:))]
        fn install_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(preset) = build::place_of(sender).and_then(|n| PRESETS.get(n))
                    && let Some(state) = self.state()
                {
                    install(&state, self, preset.id, &states::title(preset), Plan::of_preset(preset));
                }
            });
        }

        #[unsafe(method(ideAgentsRollback:))]
        fn rollback_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(preset) = build::place_of(sender).and_then(|n| PRESETS.get(n)) {
                    if let Err(error) = installs().rollback(preset.id) {
                        Alert::new(self.mtm(), &tf("{} konnte nicht zurückgesetzt werden", &[&states::title(preset)]))
                            .informative(&error.to_string())
                            .run_modal();
                    }
                    if let Some(state) = self.state() {
                        self.changed(&state);
                    }
                }
            });
        }

        #[unsafe(method(ideAgentsRemove:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let agent = build::place_of(sender).and_then(|n| removal::agent_at(n, &self.ivars().found.borrow()));
                if let Some((id, name)) = agent
                    && let Some(state) = self.state()
                {
                    removal::ask(&state, self, sender, (&id, &name));
                }
            });
        }

        #[unsafe(method(ideAgentsRemoveEntry:))]
        fn remove_entry_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(state) = self.state() else { return };
                let shown = &state.agent_registry.shown;
                let id = build::place_of(sender).and_then(|n| shown.borrow().get(n).cloned());
                if let Some(id) = id {
                    let name = removal::name_of(&id);
                    removal::ask(&state, self, sender, (&id, &name));
                }
            });
        }

        #[unsafe(method(ideAgentsFetch:))]
        fn fetch_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(state) = self.state() {
                    fetch(&state, self);
                }
            });
        }

        #[unsafe(method(ideAgentsShowRegister:))]
        fn show_register_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(state) = self.state() {
                    show_register(&state, self);
                }
            });
        }

        #[unsafe(method(ideAgentsInstallEntry:))]
        fn install_entry_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(state) = self.state() else { return };
                let shown = &state.agent_registry.shown;
                let id = build::place_of(sender).and_then(|n| shown.borrow().get(n).cloned());
                let entry = id.and_then(|id| ide_session::install::cached_register().and_then(|(r, _)| r.entry(&id).cloned()));
                if let Some(entry) = entry
                    && let Ok(plan) = Plan::of_entry(&entry)
                {
                    install(&state, self, &entry.id, &entry.name, plan);
                }
            });
        }

        #[unsafe(method(ideAgentsOwnSettings:))]
        fn own_settings_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(state) = self.state() {
                    state.show_page(AGENT_TAB);
                }
            });
        }
    }
);

fn installs() -> Installs {
    Installs::new(Installs::default_root())
}

fn link(mtm: MainThreadMarker, title: &str, target: &AgentsSettings, action: Sel, tag: isize) -> Retained<NSButton> {
    let button = ide_ui_common::util::borderless_button(mtm, title, None, action);
    set_action(&button, target, action);
    button.setTag(tag);
    button.setFont(Some(&ide_ui_agent::style::small()));
    button.setContentTintColor(Some(&paint::link()));
    button
}

/// The dot before an agent's name, or the spinner while something runs.
fn mark_view(mtm: MainThreadMarker, mark: Mark) -> Retained<NSView> {
    let view: Retained<NSView> = if mark == Mark::Busy {
        let spinner = build::spinner(mtm, NSControlSize::Small);
        build::spin(&spinner, true);
        Retained::into_super(spinner)
    } else {
        let color = match mark {
            Mark::Ready => paint::green(),
            Mark::Partial => paint::orange(),
            Mark::Absent => paint::text_faint(),
            Mark::Busy | Mark::Blank => NSColor::clearColor(),
        };
        let dot = ide_ui_agent::icon(mtm, "circle.fill", "", 8.0, &color);
        // The state beside it says in words what the dot shows.
        ide_ui_common::util::hide_from_voiceover(&dot);
        Retained::into_super(Retained::into_super(dot))
    };
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    fixed_size(&view, MARK, MARK);
    view
}

/// Installs `plan` after the user agreed, showing how far it got in the tab.
fn install(state: &Rc<State>, target: &AgentsSettings, id: &str, name: &str, plan: Plan) {
    let mtm = target.mtm();
    let plan = ide_session::install::Plan::from(plan);
    let progress = &state.agent_registry.progress;
    if progress.borrow().contains_key(id) || !ide_ui_agent::confirm_install(mtm, name, &plan) {
        return;
    }
    let (id, name) = (id.to_string(), name.to_string());
    progress
        .borrow_mut()
        .insert(id.clone(), tf("{} wird installiert …", &[&name]));
    target.changed(state);
    let step_id = id.clone();
    let (tab, shared) = (target.retain(), Rc::downgrade(state));
    let went = move |text: String| {
        let Some(state) = shared.upgrade() else { return };
        state.agent_registry.progress.borrow_mut().insert(step_id.clone(), text);
        tab.show(&state);
    };
    let failed = name.clone();
    let (tab, shared) = (target.retain(), Rc::downgrade(state));
    ide_ui_agent::install_plan(mtm, plan, &name, went, move |result| {
        let Some(state) = shared.upgrade() else { return };
        state.agent_registry.progress.borrow_mut().remove(&id);
        if let Err(error) = result
            && let Some(mtm) = MainThreadMarker::new()
        {
            Alert::new(mtm, &tf("{} wurde nicht installiert", &[&failed]))
                .informative(&error.0)
                .run_modal();
        }
        ide_ui_agent::agents_changed(&ide_ui_agent::state());
        tab.changed(&state);
        refresh_register(&state, &tab);
    });
}

/// Fetches the registry on the user's request and keeps it.
fn fetch(state: &Rc<State>, target: &AgentsSettings) {
    let progress = &state.agent_registry.progress;
    progress
        .borrow_mut()
        .insert(String::new(), t("Register wird geladen …").to_string());
    target.changed(state);
    let shared = MainThreadBound::new((target.retain(), Rc::downgrade(state)), target.mtm());
    if let Err(why) = ide_ui_common::util::spawn("acp-register", move || {
        let result = Register::fetch(&Http::new("agent register")).map(|r| r.entries.len());
        main_on_run_loop(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (tab, state) = shared.get(mtm);
            let Some(state) = state.upgrade() else { return };
            state.agent_registry.progress.borrow_mut().remove("");
            if let Err(error) = result {
                Alert::new(mtm, t("Das Register wurde nicht geladen"))
                    .informative(&error.to_string())
                    .run_modal();
            }
            tab.changed(&state);
            refresh_register(&state, tab);
        });
    }) {
        progress.borrow_mut().remove("");
        if let Some(mtm) = MainThreadMarker::new() {
            Alert::new(mtm, t("Das Register wurde nicht geladen"))
                .informative(&why.0)
                .run_modal();
        }
        target.changed(state);
    }
}

impl AgentsSettings {
    pub(crate) fn new(state: &Rc<State>, mtm: MainThreadMarker) -> Retained<AgentsSettings> {
        let this = Self::alloc(mtm).set_ivars(AgentsIvars {
            state: Rc::downgrade(state),
            agents: OnceCell::new(),
            fallbacks: OnceCell::new(),
            register: OnceCell::new(),
            waiting: Cell::new(false),
            found: RefCell::default(),
            looks: Cell::new(0),
            offers: RefCell::default(),
            app_tools: RefCell::default(),
            rules: super::stored_rules::StoredRules::new(mtm),
            rewriting: WriterShown::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The tab: what it is about, the agents in a group, their ways over ACP and the registry in others, the app's tools, the accounts, Claude's stored rules
    /// and who rewrites in the editor.
    pub(crate) fn view(&self, state: &State) -> Retained<NSView> {
        let mtm = self.mtm();
        let agents = self.ivars().agents.get_or_init(|| group_lines(mtm));
        let fallbacks = self.ivars().fallbacks.get_or_init(|| group_lines(mtm));
        let register = self.ivars().register.get_or_init(|| group_lines(mtm));
        self.reload(state);
        let mut views = vec![
            form::heading(mtm, t("Agenten")),
            form::note(
                mtm,
                t(
                    "Die Agenten, mit denen du AI-Threads startest. Bereit ist ein Agent, dessen Programm im PATH der Login-Shell liegt oder den diese App installiert hat.",
                ),
            ),
            form::note(
                mtm,
                t("Der Schalter legt fest, ob das Menü für neue Tabs den Agenten anbietet."),
            ),
        ];
        let [agents, fallbacks, register] =
            [agents, fallbacks, register].map(|lines| form::boxed(mtm, lines).into_super());
        views.push(agents.clone());
        views.extend([
            form::heading(mtm, t("Ausweichweg über ACP")),
            form::note(
                mtm,
                t(
                    "Claude, Codex und OpenCode laufen direkt über ihr eigenes Programm. Nur wo das nicht geht, etwa weil das Programm fehlt oder zu alt ist, laufen sie über ACP.",
                ),
            ),
            fallbacks.clone(),
            register,
        ]);
        let (tools, shown) = app_tools::sections(self);
        views.extend(tools);
        *self.ivars().app_tools.borrow_mut() = Some(shown);
        self.show_app_tools(state);
        views.extend(accounts::views(self));
        views.extend(self.ivars().rules.views());
        views.extend(writer::views(&writer::REWRITING, &self.ivars().rewriting, mtm));
        let content = form::stack(mtm, &views);
        ide_ui_common::scale::set_room_after(&content, ide_ui_common::style::space::XL, &agents);
        ide_ui_common::scale::set_room_after(&content, ide_ui_common::style::space::XL, &fallbacks);
        form::page(mtm, &content)
    }

    /// The agents changed, such as an installation that finished; the windows offer them anew and the tab shows them
    /// again.
    fn changed(&self, state: &State) {
        crate::host::host().agents_changed();
        self.reload(state);
    }

    /// Shows the agents again as the disk was found last, and once it was asked anew.
    pub(crate) fn reload(&self, state: &State) {
        self.ivars().rules.reload();
        self.show_app_tools(state);
        if self.ivars().agents.get().is_none() {
            return;
        }
        let env = crate::host::host().environment();
        if env.is_none() {
            self.wait_for_environment();
        }
        let look = self.ivars().looks.get() + 1;
        self.ivars().looks.set(look);
        self.show(state);
        let shared = MainThreadBound::new(self.retain(), self.mtm());
        // A thread of its own, not the lane of short reads: the look waits for the agents' `--version`.
        if let Err(why) = ide_ui_common::util::spawn("agents-look", move || {
            let found = Found::look(env);
            main_soon(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let this = shared.get(mtm);
                // A later look may have answered first.
                if this.ivars().looks.get() == look
                    && let Some(state) = this.state()
                {
                    *this.ivars().found.borrow_mut() = found;
                    this.show(&state);
                }
            });
        }) {
            ide_ui_common::diag::report("looking for the agents", why);
        }
    }

    /// Fills the groups with what was found last and how far each installation got.
    fn show(&self, state: &State) {
        let ivars = self.ivars();
        let (Some(agents), Some(fallbacks), Some(register)) =
            (ivars.agents.get(), ivars.fallbacks.get(), ivars.register.get())
        else {
            return;
        };
        let found = self.ivars().found.borrow();
        let progress = state.agent_registry.progress.borrow();
        let unknown = || unknown_state(crate::host::host().environment().is_some());
        let (mark, claude) = if found.searched {
            let adapter = found.presets.get(ide_session::agents::CLAUDE_ACP);
            claude_state(
                found.claude.as_deref(),
                adapter.is_some_and(|have| *have != found::Have::Missing),
            )
        } else {
            unknown()
        };
        self.ivars().offers.borrow_mut().clear();
        let mut lines = vec![self.line(Some(mark), ("Claude", Some(Agent::Claude.id())), &claude, &[])];
        for (n, preset) in PRESETS
            .iter()
            .enumerate()
            .filter(|(_, preset)| states::is_agent(preset))
        {
            // Codex's preset installs only its adapter, whose progress shows in the adapter's own line.
            let progress = progress.get(preset.id).filter(|_| !states::is_adapter(preset));
            let (mark, state, actions) = match (progress, found.presets.get(preset.id)) {
                (Some(progress), _) => (Mark::Busy, progress.clone(), Vec::new()),
                (None, Some(have)) => {
                    let own = found.own.get(preset.id);
                    preset_state(preset, isize::try_from(n).unwrap_or(-1), have, own)
                }
                (None, None) => {
                    let (mark, state) = unknown();
                    (mark, state, Vec::new())
                }
            };
            lines.push(self.line(Some(mark), (preset.name, Some(preset.id)), &state, &actions));
        }
        for (n, (id, name, version)) in found.installed.iter().enumerate() {
            let (mark, state, actions) = match progress.get(id) {
                Some(progress) => (Mark::Busy, progress.clone(), Vec::new()),
                None => (
                    Mark::Ready,
                    tf("Bereit · Version {}", &[version]),
                    vec![states::removal(removal::place_of_installed(n))],
                ),
            };
            lines.push(self.line(Some(mark), (name, Some(id)), &state, &actions));
        }
        lines.push(self.line(
            Some(Mark::Blank),
            (t("Eigener Agent"), Some(Agent::Own.id())),
            t("Anbieter, Modelle und Schlüssel im Tab „Eigener Agent“"),
            &[(t("Öffnen").to_string(), sel!(ideAgentsOwnSettings:), 0)],
        ));
        fill(agents, &lines);
        let ways: Vec<Retained<NSView>> = fallback_states(&found, &progress)
            .iter()
            .map(|(name, (mark, state, actions))| self.line(Some(*mark), (name, None), state, actions))
            .collect();
        fill(fallbacks, &ways);
        let (state, actions) = register_state(progress.get("").cloned(), found.register);
        fill(
            register,
            &[self.line(None, (t("ACP-Register"), None), &state, &actions)],
        );
    }

    /// The settings window's state, while the app runs.
    fn state(&self) -> Option<Rc<State>> {
        self.ivars().state.upgrade()
    }

    /// Shows the states again once the login shell's environment is there, which a fresh start still reads.
    fn wait_for_environment(&self) {
        if self.ivars().waiting.replace(true) {
            return;
        }
        let shared = MainThreadBound::new(self.retain(), self.mtm());
        if let Err(why) = ide_ui_common::util::spawn("agents-environment", move || {
            crate::host::host().wait_for_environment(Duration::from_secs(30));
            main_soon(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let tab = shared.get(mtm);
                if let Some(state) = tab.state() {
                    tab.changed(&state);
                }
            });
        }) {
            self.ivars().waiting.set(false);
            ide_ui_common::diag::report("waiting for the login shell's environment", why);
        }
    }

    /// Shows whether new tabs offer each agent, as the settings are now.
    pub(crate) fn show_offers(&self) {
        offers::show(&self.ivars().offers.borrow());
    }

    /// Shows who gets the app's tools, as the settings and the agents outside the app are now.
    pub(crate) fn show_app_tools(&self, state: &State) {
        if let Some(views) = &*self.ivars().app_tools.borrow() {
            app_tools::show(views, state);
        }
    }

    fn offer_switch(&self, id: &str, name: &str) -> Retained<NSSwitch> {
        let mut offers = self.ivars().offers.borrow_mut();
        let switch = form::switch(self.mtm(), self, sel!(ideAgentsOfferToggled:), offers::offered(id));
        switch.setTag(isize::try_from(offers.len()).unwrap_or(-1));
        let title = t("In neuen Tabs anbieten");
        switch.setToolTip(Some(&ns(title)));
        ide_ui_common::util::set_label(&switch, Some(&format!("{title}: {name}")));
        offers.push((id.to_string(), switch.clone()));
        switch
    }

    /// A line of a group: the dot of `mark` if it has one, the name with its state below it, its buttons and, for the
    /// agent of an id, the switch that offers it in new tabs.
    fn line(
        &self,
        mark: Option<Mark>,
        (name, agent): (&str, Option<&str>),
        state: &str,
        actions: &[Action],
    ) -> Retained<NSView> {
        let mtm = self.mtm();
        let mut buttons = Vec::new();
        let mut room = WIDTH - 2.0 * PADDING;
        for (title, action, tag) in actions {
            let button = build::push_button(mtm, title, self, *action);
            button.setTag(*tag);
            // The agents' buttons have the same titles; the agent's name tells them apart for VoiceOver.
            ide_ui_common::util::set_label(&button, Some(&format!("{title}: {name}")));
            buttons.push(Retained::into_super(Retained::into_super(button)));
        }
        // More than two buttons beside the text would leave it too little room, so they stand below it.
        let below = if buttons.len() > 2 {
            std::mem::take(&mut buttons)
        } else {
            Vec::new()
        };
        room -= buttons
            .iter()
            .map(|b: &Retained<NSView>| b.fittingSize().width + SPACING)
            .sum::<f64>();
        if let Some(id) = agent {
            let switch = self.offer_switch(id, name);
            room -= switch.fittingSize().width + SPACING;
            buttons.push(Retained::into_super(Retained::into_super(switch)));
        }
        let mut views = Vec::new();
        if let Some(mark) = mark {
            views.push(mark_view(mtm, mark));
            room -= MARK + SPACING;
        }
        let title = label(mtm, name);
        title.setFont(Some(&ide_ui_agent::style::body()));
        let detail = build::wrapping(mtm, state);
        detail.setFont(Some(&ide_ui_agent::style::small()));
        detail.setTextColor(Some(&paint::text_muted()));
        detail.setPreferredMaxLayoutWidth(room - SPACING);
        let text = build::column(mtm, space::XXS, &[&title, &detail]);
        if !below.is_empty() {
            let below: Vec<&NSView> = below.iter().map(|view| &**view).collect();
            text.addArrangedSubview(&build::row(mtm, SPACING, &below));
            text.setCustomSpacing_afterView(space::S, &detail);
        }
        let text: Retained<NSView> = text.into_super();
        views.push(text.clone());
        views.push(build::spacer(mtm));
        views.extend(buttons);
        let views: Vec<&NSView> = views.iter().map(|view| &**view).collect();
        let line = build::row(mtm, SPACING, &views);
        line.setEdgeInsets(build::insets(INSET, PADDING, INSET, PADDING));
        // A stack centring its views keeps its insets across them only as loosely as it hugs them, which measuring
        // the tab for the window's height overrides.
        activate([
            line.widthAnchor().constraintEqualToConstant(WIDTH),
            line.heightAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&text.heightAnchor(), 2.0 * INSET),
        ]);
        Retained::into_super(line)
    }
}

/// The room between the parts of a line.
const SPACING: f64 = 8.0;

fn group_lines(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let lines = build::column(mtm, space::NONE, &[]);
    lines.setAlignment(NSLayoutAttribute::CenterX);
    lines
}

/// Puts `lines` into `group` in place of what it showed, with a line between each two.
fn fill(group: &NSStackView, lines: &[Retained<NSView>]) {
    build::clear(group);
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            let rule = build::line(group.mtm());
            group.addArrangedSubview(&rule);
            rule.widthAnchor()
                .constraintEqualToConstant(WIDTH - 2.0 * PADDING)
                .setActive(true);
        }
        group.addArrangedSubview(line);
    }
}
