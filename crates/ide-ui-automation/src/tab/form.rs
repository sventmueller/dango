//! The form of an automation's tab: the work, its text, the schedule and the longest a run may take, in the groups of
//! the settings.

use ide_automations::wire::PromptAgent;
use ide_automations::{LONGEST_RUN, MOST_ISSUES, Moment, Weekday};
use ide_ui_common::build;
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{ns, set_label};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSButton, NSControlSize, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSPopUpButton, NSProgressIndicator, NSScrollView, NSSegmentSwitchTracking, NSSegmentedControl,
    NSSwitch, NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSArray, NSDate, NSPoint, NSRect, NSSize, NSString, NSTimeZone};
use splat_i18n::{t, tf};

use super::AutomationTab;
use crate::model::{Draft, Every, Field, Kind, modes, zone};
use crate::when::weekdays;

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
    every: Retained<NSPopUpButton>,
    minutes: Retained<NSTextField>,
    days: Retained<NSSegmentedControl>,
    day: Retained<NSPopUpButton>,
    at: Retained<NSDatePicker>,
    time: Retained<NSDatePicker>,
    most: Retained<NSTextField>,
    invalid: Retained<NSTextField>,
    text_error: Retained<NSTextField>,
    progress: Retained<NSProgressIndicator>,
    problem: Retained<NSTextField>,
    revert: Retained<NSButton>,
    save: Retained<NSButton>,
}

fn field(tab: &AutomationTab, text: &str, width: f64) -> Retained<NSTextField> {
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

/// A stack detaches hidden editors, removing their width constraints along with them.
fn show_editor(editor: &NSScrollView, shown: bool) {
    let returning = shown && editor.isHidden();
    page::show(editor, shown);
    if returning {
        // SAFETY: The editor and its enclosing stack live on the main thread.
        if let Some(stack) = unsafe { editor.superview() } {
            editor
                .widthAnchor()
                .constraintEqualToAnchor(&stack.widthAnchor())
                .setActive(true);
        }
    }
}

fn date_field(tab: &AutomationTab, elements: NSDatePickerElementFlags) -> Retained<NSDatePicker> {
    let field = NSDatePicker::new(tab.mtm());
    field.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    field.setDatePickerElements(elements);
    ide_ui_common::util::set_action(&field, tab, sel!(ideAutomationChoice:));
    field
}

/// A field for a time of day, `at`, which knows no time zone.
fn clock_field(tab: &AutomationTab, at: Moment) -> Retained<NSDatePicker> {
    let field = date_field(tab, NSDatePickerElementFlags::HourMinute);
    field.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(f64::from(at.0) * 60.0));
    field
}

/// A field for a day and time of this Mac, `seconds` since 1970.
fn time_field(tab: &AutomationTab, seconds: u64) -> Retained<NSDatePicker> {
    let elements = NSDatePickerElementFlags::HourMinute | NSDatePickerElementFlags::YearMonthDay;
    let field = date_field(tab, elements);
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(seconds as f64));
    field
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the minutes of a day and the seconds since 1970, cut to whole ones"
)]
fn clock_of(field: &NSDatePicker) -> Moment {
    Moment((field.dateValue().timeIntervalSince1970() / 60.0).rem_euclid(24.0 * 60.0) as u16)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "seconds since 1970, cut to a whole minute"
)]
fn time_of(field: &NSDatePicker) -> u64 {
    (field.dateValue().timeIntervalSince1970() / 60.0).max(0.0) as u64 * 60
}

fn days_field(tab: &AutomationTab, chosen: &[Weekday]) -> Retained<NSSegmentedControl> {
    let names: Vec<Retained<NSString>> = weekdays().iter().map(|day| ns(day)).collect();
    // SAFETY: Without a target and an action the control sends nothing; both are set below.
    let days = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&names),
            NSSegmentSwitchTracking::SelectAny,
            None,
            None,
            tab.mtm(),
        )
    };
    ide_ui_common::util::set_action(&days, tab, sel!(ideAutomationChoice:));
    days.setAccessibilityLabel(Some(&ns(t("Wochentage"))));
    for (at, day) in (0..).zip(Weekday::ALL) {
        days.setSelected_forSegment(chosen.contains(&day), at);
    }
    days
}

fn place_in<T>(list: &[T], is: impl Fn(&T) -> bool) -> usize {
    list.iter().position(is).unwrap_or(0)
}

/// The entry of `list` that `popup` has picked.
fn picked<'a, T>(popup: &NSPopUpButton, list: &'a [T]) -> Option<&'a T> {
    list.get(usize::try_from(popup.indexOfSelectedItem()).ok()?)
}

/// `known`, with the entry of `kept` where it is gone from there.
fn with_kept(known: &[PromptAgent], kept: &str) -> Vec<PromptAgent> {
    let mut agents = known.to_vec();
    if !agents.iter().any(|agent| agent.id == kept) {
        agents.push(PromptAgent {
            id: kept.to_owned(),
            name: kept.to_owned(),
        });
    }
    agents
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
        let mut mode_names = vec![t("Zuletzt gewählter").to_owned()];
        let modes = modes();
        mode_names.extend(modes.iter().map(|(_, name)| name.clone()));
        let mode = (draft.mode.as_ref()).and_then(|mode| modes.iter().position(|(id, _)| id == mode));
        let flows = [t("Einzelauftrag, ein Agent"), t("Voller Ablauf mit Planer und Prüfer")];
        let (text, text_scroll) = text_view(tab, &draft.text, TEXT_HEIGHT);
        let (criteria, criteria_scroll) = text_view(tab, &draft.criteria, CRITERIA_HEIGHT);
        criteria.setAccessibilityLabel(Some(&ns(t("Kriterien"))));
        let first = |index: usize| index.saturating_sub(1);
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
            mode: page::popup(mtm, choice, mode_names, mode.map_or(0, |mode| mode + 1)),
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
            every: page::popup(
                mtm,
                choice,
                Every::ALL.map(Every::words),
                place_in(&Every::ALL, |every| *every == draft.every),
            ),
            minutes: field(tab, &draft.minutes, 80.0),
            days: days_field(tab, &draft.days),
            day: page::popup(
                mtm,
                choice,
                (1..=31).map(|day: u8| day.to_string()),
                first(usize::from(draft.day)),
            ),
            at: clock_field(tab, draft.at),
            time: time_field(tab, draft.time),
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
        form.views = form.lay_out(tab, about);
        form
    }

    #[cfg(feature = "selftest")]
    pub(super) fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// The form's sections, one under another.
    pub(super) fn views(&self) -> Vec<Retained<NSView>> {
        self.views.clone()
    }

    fn lay_out(&self, tab: &AutomationTab, about: &About) -> Vec<Retained<NSView>> {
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
            self.work(mtm),
            page::heading_of(&self.text_title),
            self.text_scroll.retain().into_super(),
            self.text_error.retain().into_super().into_super(),
            self.note.retain().into_super().into_super(),
            self.criteria_note.retain().into_super().into_super(),
            self.criteria_scroll.retain().into_super(),
            page::heading(mtm, t("Zeitplan")),
            self.schedule(mtm, about),
            page::note(mtm, sleeps(about)),
        ]
    }

    fn work(&self, mtm: MainThreadMarker) -> Retained<NSView> {
        page::flexible_grid(
            mtm,
            &[
                Row::new(mtm, t("Name"), &self.name),
                Row::new(mtm, t("Was läuft"), &self.kind),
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

    fn schedule(&self, mtm: MainThreadMarker, about: &About) -> Retained<NSView> {
        let server_time = if about.on_this_mac {
            None
        } else {
            Some(tf("In der Zeit des Servers, {}", &[&zone(about.offset)]))
        };
        let at = Row::new(mtm, t("Uhrzeit"), &self.at);
        page::flexible_grid(
            mtm,
            &[
                Row::new(mtm, t("Wiederholung"), &self.every),
                Row::new(mtm, t("Minuten zwischen zwei Läufen"), &self.minutes),
                Row::new(mtm, t("Wochentage"), &self.days),
                Row::new(mtm, t("Tag des Monats"), &self.day).detail(mtm, t("In kürzeren Monaten am letzten Tag.")),
                match &server_time {
                    Some(words) => at.detail(mtm, words),
                    None => at,
                },
                Row::new(mtm, t("Zeitpunkt"), &self.time).detail(
                    mtm,
                    t("In der Zeit dieses Macs. Danach schaltet sich die Automation aus."),
                ),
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
        draft.criteria = self.criteria.string().to_string();
        draft.again_at_limit = self.again.state() != 0;
        if let Some(every) = picked(&self.every, &Every::ALL) {
            draft.every = *every;
        }
        draft.minutes = self.minutes.stringValue().to_string();
        draft.days = (0..)
            .zip(Weekday::ALL)
            .filter(|(at, _)| self.days.isSelectedForSegment(*at))
            .map(|(_, day)| day)
            .collect();
        draft.day = u8::try_from(self.day.indexOfSelectedItem() + 1).unwrap_or(1);
        draft.at = clock_of(&self.at);
        if draft.every == Every::Once {
            draft.time = time_of(&self.time);
        }
        draft.most = self.most.stringValue().to_string();
    }

    /// Shows the rows that go with the chosen kind of work and schedule, and whether there is something to save.
    pub(super) fn arrange(&self, draft: &Draft, dirty: bool, waiting: bool) {
        let kind = draft.kind;
        page::show(&self.agent, kind == Kind::Prompt);
        page::show(&self.mode, draft.has_modes());
        page::show(&self.flow, kind == Kind::Order);
        page::show(&self.issues, kind == Kind::Issues);
        page::show(&self.again, kind == Kind::Script);
        // The Software Factory has limits of its own.
        page::show(&self.most, matches!(kind, Kind::Prompt | Kind::Script));
        page::show(&self.text_title, kind.has_text());
        show_editor(&self.text_scroll, kind.has_text());
        page::show(&self.criteria_note, kind == Kind::Order);
        show_editor(&self.criteria_scroll, kind == Kind::Order);
        page::show(&self.minutes, draft.every == Every::Minutes);
        page::show(&self.days, draft.every == Every::Day);
        page::show(&self.day, draft.every == Every::Month);
        page::show(&self.at, matches!(draft.every, Every::Day | Every::Month));
        page::show(&self.time, draft.every == Every::Once);
        let font = if kind == Kind::Script {
            style::mono(style::CODE)
        } else {
            style::body()
        };
        ide_ui_common::ui_size::set_text_font(&self.text, &font);
        let title = match kind {
            Kind::Prompt => t("Anweisungen"),
            Kind::Script => t("Skript"),
            Kind::Order => t("Ziel"),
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

    pub(super) fn invalid(&self, field: Field, why: &str) {
        self.say(None);
        let control: &NSView = match field {
            Field::Name => &self.name,
            Field::Text => &self.text,
            Field::Days => &self.days,
            Field::Minutes => &self.minutes,
            Field::Time => &self.time,
            Field::Duration => &self.most,
        };
        let message = if field == Field::Text {
            &self.text_error
        } else {
            page::place_under(control, &self.invalid);
            &self.invalid
        };
        if let Some(window) = control.window() {
            window.makeFirstResponder(Some(control));
        }
        reveal(message, why);
    }

    pub(super) fn say(&self, problem: Option<&str>) {
        for field in [&self.invalid, &self.text_error, &self.problem] {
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
