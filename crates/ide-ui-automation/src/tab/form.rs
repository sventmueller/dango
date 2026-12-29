//! The form of an automation's tab: the work, its text, the schedule and the longest a run may take, in the groups of
//! the settings.

use ide_automations::wire::PromptAgent;
use ide_automations::{LONGEST_RUN, MOST_ISSUES};
use ide_core::explain::Explained;
use ide_ui_common::build;
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{ns, set_label};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSButton, NSControlSize, NSPopUpButton, NSProgressIndicator,
    NSScrollView, NSSwitch, NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::AutomationTab;
use super::distant::TargetForm;
use super::schedule::ScheduleForm;
use super::services::{Consent, ServicesForm};
use crate::draft::{Draft, Field, Kind, last_mode, modes};

const TEXT_HEIGHT: f64 = 150.0;
const CRITERIA_HEIGHT: f64 = 60.0;
const FIELD: f64 = 260.0;

/// What the form shows around the automation.
pub(super) struct About {
    pub(super) new: bool,
    /// How far the server's time is ahead of UTC, in minutes.
    pub(super) offset: i32,
    pub(super) agents: Vec<PromptAgent>,
    /// The server has a Software Factory.
    pub(super) orders: bool,
    pub(super) on_this_mac: bool,
    /// Why the server connects no services; none where it does.
    pub(super) no_services: Option<String>,
}

pub(super) struct Form {
    kinds: Vec<Kind>,
    agents: Vec<PromptAgent>,
    views: Vec<Retained<NSView>>,
    title: Retained<NSTextField>,
    pub(super) name: Retained<NSTextField>,
    pub(super) kind: Retained<NSPopUpButton>,
    agent: Retained<NSPopUpButton>,
    mode: Retained<NSPopUpButton>,
    flow: Retained<NSPopUpButton>,
    issues: Retained<NSPopUpButton>,
    again: Retained<NSSwitch>,
    pub(super) text: Retained<NSTextView>,
    text_scroll: Retained<NSScrollView>,
    text_title: Retained<NSTextField>,
    note: Retained<NSTextField>,
    criteria: Retained<NSTextView>,
    criteria_note: Retained<NSTextField>,
    criteria_scroll: Retained<NSScrollView>,
    pub(super) target: TargetForm,
    pub(super) services: ServicesForm,
    pub(super) consent: Consent,
    pub(super) schedule: ScheduleForm,
    most: Retained<NSTextField>,
    invalid: Retained<NSTextField>,
    text_error: Retained<NSTextField>,
    progress: Retained<NSProgressIndicator>,
    problem: Retained<NSTextField>,
    revert: Retained<NSButton>,
    save: Retained<NSButton>,
}

pub(super) fn field(tab: &AutomationTab, text: &str, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(text), tab.mtm());
    let size = field.widthAnchor().constraintEqualToConstant(width);
    size.setPriority(850.0);
    size.setActive(true);
    field
        .widthAnchor()
        .constraintGreaterThanOrEqualToConstant(width.min(120.0))
        .setActive(true);
    // SAFETY: The tab keeps the field in its form, and the field its delegate as a zeroing weak reference.
    unsafe { field.setDelegate(Some(tab.as_field_delegate())) };
    field
}

/// An editable text of its own, which takes code as it is typed.
fn text_view(tab: &AutomationTab, text: &str, height: f64) -> (Retained<NSTextView>, Retained<NSScrollView>) {
    let mtm = tab.mtm();
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(page::WIDTH, height));
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setMinSize(NSSize::new(0.0, height));
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setVerticallyResizable(true);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setRichText(false);
    view.setAllowsUndo(true);
    view.setAutomaticQuoteSubstitutionEnabled(false);
    view.setAutomaticDashSubstitutionEnabled(false);
    view.setAutomaticTextReplacementEnabled(false);
    view.setAutomaticSpellingCorrectionEnabled(false);
    view.setTextContainerInset(NSSize::new(4.0, 6.0));
    view.setString(&ns(text));
    view.setDelegate(Some(tab.as_text_delegate()));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&view));
    scroll.setAutohidesScrollers(true);
    build::fixed_height(&scroll, height);
    (view, scroll)
}

/// Shows or hides `view`, which is as wide as the tab's stack.
pub(super) fn show_full(view: &NSView, shown: bool) {
    let returning = shown && view.isHidden();
    page::show(view, shown);
    if returning {
        widen(view);
    }
}

/// Makes a view that came back as wide as its stack: a stack detaches hidden views, which removes their width
/// constraints.
pub(super) fn widen(view: &NSView) {
    // SAFETY: The view and its enclosing stack live on the main thread.
    if let Some(stack) = unsafe { view.superview() } {
        view.widthAnchor()
            .constraintEqualToAnchor(&stack.widthAnchor())
            .setActive(true);
    }
}

pub(super) fn place_in<T>(list: &[T], is: impl Fn(&T) -> bool) -> usize {
    list.iter().position(is).unwrap_or(0)
}

/// The entry of `list` that `popup` has picked.
pub(super) fn picked<'a, T>(popup: &NSPopUpButton, list: &'a [T]) -> Option<&'a T> {
    list.get(usize::try_from(popup.indexOfSelectedItem()).ok()?)
}

/// `known`, with the entry of `kept` where it is gone from there.
fn with_kept(known: &[PromptAgent], kept: &str) -> Vec<PromptAgent> {
    let mut agents = known.to_vec();
    if !agents.iter().any(|agent| agent.id == kept) {
        agents.push(PromptAgent {
            id: kept.to_owned(),
            name: kept.to_owned(),
            mode: None,
        });
    }
    agents
}

/// The menu of the modes an agent can work in, whose first entry leaves it to the agent.
fn mode_menu(tab: &AutomationTab, draft: &Draft, agents: &[PromptAgent]) -> Retained<NSPopUpButton> {
    let modes = modes();
    let mode = (draft.mode.as_ref()).and_then(|mode| modes.iter().position(|(id, _)| id == mode));
    let names = modes.into_iter().map(|(_, name)| name);
    let names = std::iter::once(last_mode(agents)).chain(names);
    let choice = (tab as &AnyObject, sel!(ideAutomationChoice:));
    page::popup(tab.mtm(), choice, names, mode.map_or(0, |mode| mode + 1))
}

impl Form {
    pub(super) fn new(tab: &AutomationTab, draft: &Draft, about: &About) -> Form {
        let mtm = tab.mtm();
        let choice = (tab as &AnyObject, sel!(ideAutomationChoice:));
        let mut kinds = Kind::offered(about.orders).to_vec();
        if !kinds.contains(&draft.kind) {
            kinds.push(draft.kind);
        }
        let agents = with_kept(&about.agents, &draft.agent);
        let flows = [t("Einzelauftrag, ein Agent"), t("Voller Ablauf mit Planer und Prüfer")];
        let (text, text_scroll) = text_view(tab, &draft.text, TEXT_HEIGHT);
        let (criteria, criteria_scroll) = text_view(tab, &draft.criteria, CRITERIA_HEIGHT);
        criteria.setAccessibilityLabel(Some(&ns(t("Kriterien"))));
        let first = |index: usize| index.saturating_sub(1);
        let (services, limited) = ServicesForm::new(tab, draft);
        let mut form = Form {
            views: Vec::new(),
            title: build::wrapping(
                mtm,
                if about.new {
                    t("Neue Automation")
                } else {
                    t("Automation")
                },
            ),
            name: field(tab, &draft.name, FIELD),
            kind: page::popup(
                mtm,
                choice,
                kinds.iter().map(|kind| kind.words()),
                place_in(&kinds, |kind| *kind == draft.kind),
            ),
            agent: page::popup(
                mtm,
                choice,
                agents.iter().map(|agent| &agent.name),
                place_in(&agents, |agent| agent.id == draft.agent),
            ),
            mode: mode_menu(tab, draft, &about.agents),
            flow: page::popup(mtm, choice, flows, usize::from(draft.full)),
            issues: page::popup(
                mtm,
                choice,
                (1..=MOST_ISSUES).map(|most| most.to_string()),
                first(usize::try_from(draft.issues).unwrap_or(1)),
            ),
            again: page::switch(mtm, tab, sel!(ideAutomationChoice:), draft.again_at_limit),
            text,
            text_scroll,
            text_title: build::wrapping(mtm, ""),
            note: page::note_field(mtm, "", page::WIDTH),
            criteria,
            criteria_note: page::note_field(
                mtm,
                t(
                    "Kriterien, eines je Zeile. Der Agent bekommt sie als Vorgabe; beim Einzelauftrag sind sie freiwillig.",
                ),
                page::WIDTH,
            ),
            criteria_scroll,
            target: TargetForm::new(tab, draft),
            services,
            consent: Consent::new(tab),
            schedule: ScheduleForm::new(tab, draft),
            most: field(tab, &draft.most, 80.0),
            invalid: page::problem(mtm),
            text_error: page::problem(mtm),
            progress: build::spinner(mtm, NSControlSize::Small),
            problem: page::problem(mtm),
            revert: build::push_button(
                mtm,
                if about.new { t("Verwerfen") } else { t("Zurücksetzen") },
                tab,
                sel!(ideAutomationRevert:),
            ),
            save: build::push_button(mtm, t("Sichern"), tab, sel!(ideAutomationSave:)),
            kinds,
            agents,
        };
        form.again.setControlSize(NSControlSize::Mini);
        form.most.setPlaceholderString(Some(&ns(&LONGEST_RUN.to_string())));
        form.views = form.lay_out(tab, about, limited);
        if let Some(why) = &about.no_services {
            form.refuse_services(why);
        }
        form
    }

    fn refuse_services(&self, why: &str) {
        let place = self.kinds.iter().position(|kind| *kind == Kind::Connected);
        let place = place.and_then(|place| isize::try_from(place).ok());
        if let Some(entry) = place.and_then(|place| self.kind.itemAtIndex(place)) {
            self.kind.setAutoenablesItems(false);
            entry.setEnabled(false);
            entry.setToolTip(Some(&ns(why)));
        }
    }

    #[cfg(feature = "selftest")]
    pub(super) fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// The form's sections, one under another.
    pub(super) fn views(&self) -> Vec<Retained<NSView>> {
        self.views.clone()
    }

    fn lay_out(&self, tab: &AutomationTab, about: &About, limited: [Row; 3]) -> Vec<Retained<NSView>> {
        let mtm = tab.mtm();
        let title = page::heading_of(&self.title);
        set_label(&self.save, Some(t("Sichern")));
        self.progress.setAccessibilityLabel(Some(&ns(t("Sichern"))));
        let buttons = build::row(
            mtm,
            space::M,
            &[&title, &build::spacer(mtm), &self.progress, &self.revert, &self.save],
        );
        vec![
            buttons.into_super(),
            self.problem.retain().into_super().into_super(),
            self.consent.frame.clone(),
            self.work(mtm, about, limited),
            page::heading_of(&self.text_title),
            self.text_scroll.retain().into_super(),
            self.text_error.retain().into_super().into_super(),
            self.note.retain().into_super().into_super(),
            self.criteria_note.retain().into_super().into_super(),
            self.criteria_scroll.retain().into_super(),
            self.services.column.retain().into_super(),
            self.services.error.retain().into_super().into_super(),
            page::heading(mtm, t("Zeitplan")),
            self.schedule.group(mtm, about),
            page::note(mtm, sleeps(about)),
        ]
    }

    fn work(&self, mtm: MainThreadMarker, about: &About, [limited, model, goes_to]: [Row; 3]) -> Retained<NSView> {
        let kind = Row::new(mtm, t("Was läuft"), &self.kind);
        let kind = match &about.no_services {
            Some(why) => kind.detail(mtm, &format!("{}: {why}", Kind::Connected.words())),
            None => kind,
        };
        page::flexible_grid(
            mtm,
            &[
                Row::new(mtm, t("Name"), &self.name),
                kind,
                limited,
                model,
                goes_to,
                self.target.row(mtm),
                Row::new(mtm, t("Agent"), &self.agent),
                Row::new(mtm, t("Modus"), &self.mode).detail(
                    mtm,
                    t("Fragt der Agent nach einer Erlaubnis, wartet er, bis du sie auf einem Gerät gibst."),
                ),
                Row::new(mtm, t("Ablauf"), &self.flow).detail(
                    mtm,
                    t("Beide enden mit den Prüfbefehlen des Projekts und deiner Abnahme."),
                ),
                Row::new(mtm, t("Issues je Lauf höchstens"), &self.issues),
                Row::new(mtm, t("Am Limit mit dem nächsten Abo wiederholen"), &self.again).detail(
                    mtm,
                    t(
                        "Scheitert das Skript, weil das Abo am Limit ist, läuft es noch einmal ganz von vorn. Nur wenn der automatische Wechsel eingeschaltet ist.",
                    ),
                ),
                Row::new(mtm, t("Höchstdauer in Minuten"), &self.most)
                    .detail(mtm, t("Danach wird der Lauf angehalten und gilt als fehlgeschlagen.")),
            ],
        )
    }

    /// Takes the values of the form into `draft`.
    pub(super) fn take_in(&self, draft: &mut Draft) {
        draft.name = self.name.stringValue().to_string();
        if let Some(kind) = picked(&self.kind, &self.kinds) {
            draft.kind = *kind;
        }
        if let Some(agent) = picked(&self.agent, &self.agents) {
            draft.agent.clone_from(&agent.id);
        }
        if draft.has_modes() {
            let mode = usize::try_from(self.mode.indexOfSelectedItem() - 1).ok();
            draft.mode = mode.and_then(|mode| modes().into_iter().nth(mode)).map(|(id, _)| id);
        }
        draft.full = self.flow.indexOfSelectedItem() == 1;
        draft.issues = u32::try_from(self.issues.indexOfSelectedItem() + 1).unwrap_or(1);
        draft.text = self.text.string().to_string();
        self.target.take_in(draft);
        self.services.take_in(draft);
        draft.criteria = self.criteria.string().to_string();
        draft.again_at_limit = self.again.state() != 0;
        self.schedule.take_in(draft);
        draft.most = self.most.stringValue().to_string();
    }

    /// Shows the rows that go with the chosen kind of work and schedule, and whether there is something to save.
    pub(super) fn arrange(&self, draft: &Draft, dirty: bool, waiting: bool) {
        let kind = draft.kind;
        page::show(&self.agent, kind == Kind::Prompt);
        page::show(&self.mode, draft.has_modes());
        page::show(&self.flow, kind == Kind::Order);
        page::show(&self.target.menu, kind == Kind::Distant);
        page::show(&self.issues, kind == Kind::Issues);
        page::show(&self.again, kind == Kind::Script);
        // The Software Factory has limits of its own.
        page::show(
            &self.most,
            matches!(kind, Kind::Prompt | Kind::Connected | Kind::Script),
        );
        page::show(&self.text_title, kind.has_text());
        show_full(&self.text_scroll, kind.has_text());
        page::show(&self.criteria_note, kind == Kind::Order);
        show_full(&self.criteria_scroll, kind == Kind::Order);
        self.schedule.arrange(draft);
        let font = if kind == Kind::Script {
            style::mono(style::CODE)
        } else {
            style::body()
        };
        ide_ui_common::ui_size::set_text_font(&self.text, &font);
        let title = match kind {
            Kind::Prompt | Kind::Connected => t("Anweisungen"),
            Kind::Script => t("Skript"),
            Kind::Order | Kind::Distant => t("Ziel"),
            Kind::Issues => "",
        };
        self.text_title.setStringValue(&ns(title));
        self.text.setAccessibilityLabel(Some(&ns(title)));
        self.note.setStringValue(&ns(kind.note()));
        self.save.setEnabled(dirty && !waiting);
        self.revert.setEnabled(dirty && !waiting);
        build::spin(&self.progress, waiting);
    }

    /// The first save may have finished while the user was already editing again.
    pub(super) fn saved(&self) {
        self.title.setStringValue(&ns(t("Automation")));
        self.revert.setTitle(&ns(t("Zurücksetzen")));
    }

    pub(super) fn invalid(&self, field: Field, Explained(why): &Explained) {
        self.say(None);
        let control: &NSView = match field {
            Field::Name => &self.name,
            Field::Target => &self.target.menu,
            Field::Model => &self.services.model,
            Field::Text => &self.text,
            Field::Uses => &self.services.column,
            Field::Every | Field::Days | Field::Minutes | Field::Time => self.schedule.control(field),
            Field::Duration => &self.most,
        };
        let message = match field {
            Field::Text => &self.text_error,
            Field::Uses => &self.services.error,
            _ => {
                page::place_under(control, &self.invalid);
                &self.invalid
            }
        };
        if let Some(window) = control.window() {
            window.makeFirstResponder(Some(control));
        }
        reveal(message, why);
    }

    pub(super) fn say(&self, problem: Option<&str>) {
        for field in [&self.invalid, &self.text_error, &self.services.error, &self.problem] {
            if !field.isHidden() {
                page::show(field, false);
            }
        }
        if let Some(why) = problem {
            reveal(&self.problem, why);
        }
    }
}

fn reveal(field: &NSTextField, why: &str) {
    field.setStringValue(&ns(why));
    page::show(field, true);
    if let Some(content) = field.window().and_then(|window| window.contentView()) {
        content.layoutSubtreeIfNeeded();
    }
    field.scrollRectToVisible(field.bounds());
    ide_ui_common::panel::announce(field.mtm(), why);
}

/// What becomes of a time the server's machine sleeps through.
fn sleeps(about: &About) -> &'static str {
    if about.on_this_mac {
        t(
            "Läuft auf diesem Mac, auch wenn die App beendet ist. Schläft der Mac zur geplanten Zeit, holt er den Lauf beim Aufwachen einmal nach.",
        )
    } else {
        t("Läuft auf dem Server, auch wenn dieser Mac schläft oder aus ist.")
    }
}
