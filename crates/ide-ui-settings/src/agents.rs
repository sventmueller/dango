//! The Agents tab of the settings (E5, E58): every agent a thread can run and whether this Mac has it — Claude
//! through its own program, the own agent, the ACP presets with their adapters, agents installed from the registry —
//! with the ways to install, update or go back; and the ACP registry, fetched only when the user asks, in a window of
//! its own with each entry installable on the user's word.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime};

use dispatch2::MainThreadBound;
use ide_acp::Installs;
use ide_acp::install::Plan;
use ide_acp::register::{PRESETS, Preset, Register};
use ide_core::lane::READS;
use ide_net::Http;
use ide_ui_agent::Agent;
use ide_ui_common::alert::Alert;
use ide_ui_common::disk;
use ide_ui_common::paint;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSColor, NSControlSize, NSLayoutAttribute, NSProgressIndicator, NSProgressIndicatorStyle,
    NSStackView, NSSwitch, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::state::{AGENT_TAB, State};
use crate::writer::{self, WriterShown};
use ide_ui_common::util::{activate, fixed_size, guarded, main_soon, ns, set_action};

use super::form::{self, WIDTH};
use crate::model::agents::missing;
use found::{Found, Have};
use register_window::{refresh_register, show_register};

mod accounts;
mod found;
mod offers;
mod register_window;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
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
    /// Part of it is there, such as an agent's program without its adapter.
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
    register: OnceCell<Retained<NSStackView>>,
    /// Whether a thread waits for the login shell's environment, which the states need.
    waiting: Cell<bool>,
    /// What the disk said last of the agents this Mac has.
    found: RefCell<Found>,
    /// Counts the looks at the disk, so that only the latest one's answer shows.
    looks: Cell<u64>,
    /// The switches that say whether new tabs offer an agent, each with the agent's id; their tags count them.
    offers: RefCell<Vec<(String, Retained<NSSwitch>)>>,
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

        #[unsafe(method(ideAgentsOfferToggled:))]
        fn offer_toggled(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let id = usize::try_from(tag(sender))
                    .ok()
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
                if let Some(preset) = usize::try_from(tag(sender)).ok().and_then(|n| PRESETS.get(n))
                    && let Some(state) = self.state()
                {
                    install(&state, self, preset.id, preset.name, Plan::of_preset(preset));
                }
            });
        }

        #[unsafe(method(ideAgentsRollback:))]
        fn rollback_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(preset) = usize::try_from(tag(sender)).ok().and_then(|n| PRESETS.get(n)) {
                    if let Err(error) = installs().rollback(preset.id) {
                        Alert::new(self.mtm(), &tf("{} konnte nicht zurückgesetzt werden", &[preset.name]))
                            .informative(&error.to_string())
                            .run_modal();
                    }
                    if let Some(state) = self.state() {
                        self.changed(&state);
                    }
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
                let id = usize::try_from(tag(sender)).ok().and_then(|n| shown.borrow().get(n).cloned());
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

fn tag(sender: Option<&AnyObject>) -> isize {
    // SAFETY: Every sender of these actions is a control, which answers `tag`.
    sender.map_or(-1, |s| unsafe { msg_send![s, tag] })
}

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

fn push(mtm: MainThreadMarker, title: &str, target: &AgentsSettings, action: Sel, tag: isize) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button.setTag(tag);
    button.setBezelStyle(NSBezelStyle::Push);
    button
}

/// The dot before an agent's name, or the spinner while something runs.
fn mark_view(mtm: MainThreadMarker, mark: Mark) -> Retained<NSView> {
    let view: Retained<NSView> = if mark == Mark::Busy {
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        // SAFETY: A nil sender is what AppKit's own callers pass.
        unsafe { spinner.startAnimation(None) };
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
        tab.changed(&state);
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
        ide_ui_agent::agents_changed();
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
        main_soon(move || {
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

/// What the tab says about `preset`, at `index` of the presets, of which this Mac has `have`, and what it offers. An
/// adapter whose agent's own program is there says so, and Claude over ACP, only a fallback for Claude's own connection,
/// never reads as Claude missing.
fn preset_state(preset: &Preset, index: isize, have: &Have) -> (Mark, String, Vec<Action>) {
    let mut actions = Vec::new();
    let mut mark = Mark::Ready;
    let state = match have {
        Have::OnPath => tf("Bereit · {} im PATH", &[preset.on_path.0]),
        Have::Installed { version, previous } => {
            let pinned = preset.pinned.version();
            if *version != pinned {
                actions.push((tf("Auf {} aktualisieren", &[pinned]), sel!(ideAgentsInstall:), index));
            }
            if let Some(previous) = previous {
                actions.push((tf("Zurück zu {}", &[previous]), sel!(ideAgentsRollback:), index));
            }
            tf("Bereit · Version {}", &[version])
        }
        Have::Ready => t("Bereit").to_string(),
        Have::Missing { cli, claude } => {
            let (state, button) = missing(preset, *cli, *claude);
            mark = if *cli && !*claude && preset.cli.is_some() {
                Mark::Partial
            } else {
                Mark::Absent
            };
            actions.push((button.to_string(), sel!(ideAgentsInstall:), index));
            state
        }
    };
    (mark, state, actions)
}

/// What the tab says about an agent the disk was not asked about yet: that the login shell's environment is still read,
/// or that the search runs.
fn unknown_state(has_environment: bool) -> (Mark, String) {
    let words = if has_environment {
        t("Wird gesucht …")
    } else {
        t("Umgebung der Login-Shell wird gelesen …")
    };
    (Mark::Busy, words.to_string())
}

/// What the tab says about Claude's own connection (E21), whose program is at `program`.
fn claude_state(program: Option<&Path>) -> (Mark, String) {
    match program {
        Some(path) => (
            Mark::Ready,
            tf("Bereit · {}", &[&ide_ui_common::panel::display_path(path)]),
        ),
        None => (
            Mark::Absent,
            t("Nicht gefunden: claude im Terminal installieren und dort anmelden").to_string(),
        ),
    }
}

/// What the tab says about the registry, which lists so many agents since then, or about the fetch that got to
/// `progress`, and what it offers.
fn register_state(progress: Option<String>, register: Option<(usize, SystemTime)>) -> (String, Vec<Action>) {
    match (progress, register) {
        (Some(progress), _) => (progress, Vec::new()),
        (None, Some((entries, at))) => (
            tf("{} Agenten, Stand {}", &[&entries.to_string(), &ide_ui_agent::age(at)]),
            vec![
                (t("Anzeigen …").to_string(), sel!(ideAgentsShowRegister:), 0),
                (t("Neu laden").to_string(), sel!(ideAgentsFetch:), 0),
            ],
        ),
        (None, None) => (
            t("Noch nicht geladen").to_string(),
            vec![(t("Register laden").to_string(), sel!(ideAgentsFetch:), 0)],
        ),
    }
}

impl AgentsSettings {
    pub(crate) fn new(state: &Rc<State>, mtm: MainThreadMarker) -> Retained<AgentsSettings> {
        let this = Self::alloc(mtm).set_ivars(AgentsIvars {
            state: Rc::downgrade(state),
            agents: OnceCell::new(),
            register: OnceCell::new(),
            waiting: Cell::new(false),
            found: RefCell::default(),
            looks: Cell::new(0),
            offers: RefCell::default(),
            rules: super::stored_rules::StoredRules::new(mtm),
            rewriting: WriterShown::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The tab: what it is about, the agents in a group, the registry in another, the accounts, Claude's stored rules
    /// and who rewrites in the editor.
    pub(crate) fn view(&self, state: &State) -> Retained<NSView> {
        let mtm = self.mtm();
        let agents = self.ivars().agents.get_or_init(|| group_lines(mtm));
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
        let groups: Vec<Retained<NSView>> = [agents, register]
            .into_iter()
            .map(|lines| form::boxed(mtm, lines).into_super())
            .collect();
        views.extend(groups.iter().cloned());
        views.extend(accounts::views(self));
        views.extend(self.ivars().rules.views());
        views.extend(writer::views(&writer::REWRITING, &self.ivars().rewriting, mtm));
        let content = form::stack(mtm, &views);
        ide_ui_common::scale::set_room_after(&content, ide_ui_common::style::space::XL, &groups[0]);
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
        if self.ivars().agents.get().is_none() {
            return;
        }
        let env = crate::host::host().environment();
        if env.is_none() {
            self.wait_for_environment();
        }
        let look = self.ivars().looks.get() + 1;
        self.ivars().looks.set(look);
        let shown = Rc::new(Cell::new(false));
        let (this, answered) = (self.retain(), Rc::clone(&shown));
        disk::asked_here(
            self.mtm(),
            &READS,
            "looking for the agents",
            move || Found::look(env),
            move |found| {
                // A later look may have answered first.
                if this.ivars().looks.get() == look
                    && let Some(state) = this.state()
                {
                    *this.ivars().found.borrow_mut() = found;
                    this.show(&state);
                    answered.set(true);
                }
            },
        );
        if !shown.get() {
            self.show(state);
        }
    }

    /// Fills the groups with what was found last and how far each installation got.
    fn show(&self, state: &State) {
        let (Some(agents), Some(register)) = (self.ivars().agents.get(), self.ivars().register.get()) else {
            return;
        };
        let found = self.ivars().found.borrow();
        let progress = state.agent_registry.progress.borrow();
        let unknown = || unknown_state(crate::host::host().environment().is_some());
        let (mark, claude) = if found.searched {
            claude_state(found.claude.as_deref())
        } else {
            unknown()
        };
        self.ivars().offers.borrow_mut().clear();
        let mut lines = vec![self.line(Some(mark), ("Claude", Some(Agent::Claude.id())), &claude, &[])];
        for (n, preset) in PRESETS.iter().enumerate().filter(|(_, preset)| preset.offered) {
            let (mark, state, actions) = match (progress.get(preset.id), found.presets.get(preset.id)) {
                (Some(progress), _) => (Mark::Busy, progress.clone(), Vec::new()),
                (None, Some(have)) => preset_state(preset, isize::try_from(n).unwrap_or(-1), have),
                (None, None) => {
                    let (mark, state) = unknown();
                    (mark, state, Vec::new())
                }
            };
            let name = if preset.id == "claude-acp" {
                t("Claude über ACP (Ausweichweg)")
            } else {
                preset.name
            };
            lines.push(self.line(Some(mark), (name, Some(preset.id)), &state, &actions));
        }
        for (id, name, version) in &found.installed {
            let state = tf("Bereit · Version {}", &[version]);
            lines.push(self.line(Some(Mark::Ready), (name, Some(id)), &state, &[]));
        }
        lines.push(self.line(
            Some(Mark::Blank),
            (t("Eigener Agent"), Some(Agent::Own.id())),
            t("Anbieter, Modelle und Schlüssel im Tab „Eigener Agent“"),
            &[(t("Öffnen").to_string(), sel!(ideAgentsOwnSettings:), 0)],
        ));
        fill(agents, &lines);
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

    /// The switch that says whether new tabs offer the agent `id`, called `name`.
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
            let button = push(mtm, title, self, *action, *tag);
            // The agents' buttons have the same titles; the agent's name tells them apart for VoiceOver.
            ide_ui_common::util::set_label(&button, Some(&format!("{title}: {name}")));
            room -= button.fittingSize().width + SPACING;
            buttons.push(Retained::into_super(Retained::into_super(button)));
        }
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
        let title = NSTextField::labelWithString(&ns(name), mtm);
        title.setFont(Some(&ide_ui_agent::style::body()));
        let detail = NSTextField::wrappingLabelWithString(&ns(state), mtm);
        detail.setFont(Some(&ide_ui_agent::style::small()));
        detail.setTextColor(Some(&paint::text_muted()));
        detail.setPreferredMaxLayoutWidth(room - SPACING);
        let text = NSStackView::new(mtm);
        text.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        text.setAlignment(NSLayoutAttribute::Leading);
        text.setSpacing(ide_ui_common::style::space::XXS);
        text.addArrangedSubview(&title);
        text.addArrangedSubview(&detail);
        let text: Retained<NSView> = Retained::into_super(text);
        views.push(text.clone());
        views.push(ide_ui_agent::agent_panel::spacer(mtm));
        views.extend(buttons);
        let line = NSStackView::new(mtm);
        line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        line.setAlignment(NSLayoutAttribute::CenterY);
        line.setSpacing(SPACING);
        line.setEdgeInsets(ide_ui_agent::insets(INSET, PADDING, INSET, PADDING));
        for view in &views {
            line.addArrangedSubview(view);
        }
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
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

/// The column a group's lines stand in.
fn group_lines(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let lines = NSStackView::new(mtm);
    lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    lines.setAlignment(NSLayoutAttribute::CenterX);
    lines.setSpacing(ide_ui_common::style::space::NONE);
    lines
}

/// Puts `lines` into `group` in place of what it showed, with a line between each two.
fn fill(group: &NSStackView, lines: &[Retained<NSView>]) {
    for view in group.arrangedSubviews().iter() {
        group.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            let rule = ide_ui_agent::separator(group.mtm());
            group.addArrangedSubview(&rule);
            rule.widthAnchor()
                .constraintEqualToConstant(WIDTH - 2.0 * PADDING)
                .setActive(true);
        }
        group.addArrangedSubview(line);
    }
}
