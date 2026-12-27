//! The sheet that adds or changes an automation: what runs, where and when. It stays open until the server took the
//! automation, and says why where it did not.

use std::cell::{OnceCell, RefCell};

use ide_automations::wire::{AutomationList, Call, PromptAgent};
use ide_automations::{Moment, Weekday};
use ide_core::explain::Explained;
use ide_ui_common::build;
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{guarded, ns, set_label};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSPopUpButton, NSScrollView, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSSwitch,
    NSTextField, NSTextView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSDate, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimeZone};
use splat_i18n::{t, tf};

use super::rows::weekdays;
use crate::form::{self, Row};
use crate::host::host;
use crate::model::kept::{Answer, Ask, Draft, Every, Place, modes, zone};

const TEXT_HEIGHT: f64 = 130.0;
const FIELD: f64 = 260.0;

/// What the sheet shows around the automation.
pub(crate) struct About {
    pub(super) server: String,
    pub(super) title: String,
    /// How far the server's time is ahead of UTC, in minutes.
    pub(super) offset: i32,
    pub(super) places: Vec<Place>,
    pub(super) agents: Vec<PromptAgent>,
}

/// Hears the server's automations once the sheet closed, or nothing where the user cancelled.
type Closed = Box<dyn Fn(Option<AutomationList>)>;

pub(crate) struct Ivars {
    about: About,
    draft: RefCell<Draft>,
    closed: Closed,
    ui: OnceCell<Ui>,
}

struct Ui {
    parent: Retained<NSWindow>,
    panel: Retained<NSWindow>,
    name: Retained<NSTextField>,
    place: Retained<NSPopUpButton>,
    kind: Retained<NSPopUpButton>,
    agent: Retained<NSPopUpButton>,
    mode: Retained<NSPopUpButton>,
    text: Retained<NSTextView>,
    text_note: Retained<NSTextField>,
    again: Retained<NSSwitch>,
    every: Retained<NSPopUpButton>,
    minutes: Retained<NSTextField>,
    days: Retained<NSSegmentedControl>,
    day: Retained<NSPopUpButton>,
    at: Retained<NSDatePicker>,
    problem: Retained<NSTextField>,
    save: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AutomationSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationSheet"]
    #[ivars = Ivars]
    pub(crate) struct AutomationSheet;

    unsafe impl NSObjectProtocol for AutomationSheet {}

    impl AutomationSheet {
        #[unsafe(method(ideAutomationChoice:))]
        fn choice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.take_in();
                self.arrange();
            });
        }

        #[unsafe(method(ideAutomationCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close(None));
        }

        #[unsafe(method(ideAutomationSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }
    }
);

/// Shows the sheet with `draft` on `parent`; the caller keeps it until `closed` ran.
pub(super) fn show(parent: &NSWindow, about: About, draft: Draft, closed: Closed) -> Retained<AutomationSheet> {
    let mtm = parent.mtm();
    let ivars = Ivars {
        about,
        draft: RefCell::new(draft),
        closed,
        ui: OnceCell::new(),
    };
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<AutomationSheet> =
        unsafe { msg_send![super(AutomationSheet::alloc(mtm).set_ivars(ivars)), init] };
    let ui = sheet.build(mtm, parent);
    let (panel, name) = (ui.panel.clone(), ui.name.clone());
    let _ = sheet.ivars().ui.set(ui);
    sheet.arrange();
    parent.beginSheet_completionHandler(&panel, None);
    panel.makeFirstResponder(Some(&name));
    sheet
}

fn field(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(text), mtm);
    build::fixed_width(&field, width);
    field
}

/// An editable text of its own, which takes code as it is typed.
fn text_view(mtm: MainThreadMarker, text: &str) -> (Retained<NSTextView>, Retained<NSScrollView>) {
    let size = NSSize::new(form::WIDTH, TEXT_HEIGHT);
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), size);
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setMinSize(NSSize::new(0.0, TEXT_HEIGHT));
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
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&view));
    build::fixed_width(&scroll, form::WIDTH);
    build::fixed_height(&scroll, TEXT_HEIGHT);
    (view, scroll)
}

/// A field for a time of day, `at`, which knows no time zone.
fn time_field(mtm: MainThreadMarker, at: Moment) -> Retained<NSDatePicker> {
    let field = NSDatePicker::new(mtm);
    field.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    field.setDatePickerElements(NSDatePickerElementFlags::HourMinute);
    field.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(f64::from(at.0) * 60.0));
    field
}

fn time_of(field: &NSDatePicker) -> Moment {
    let minutes = (field.dateValue().timeIntervalSince1970() / 60.0).rem_euclid(24.0 * 60.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the minutes of a day, cut to whole ones"
    )]
    Moment(minutes as u16)
}

fn place_in<T>(list: &[T], is: impl Fn(&T) -> bool) -> usize {
    list.iter().position(is).unwrap_or(0)
}

/// The entry of `list` that `popup` has picked.
fn picked<'a, T>(popup: &NSPopUpButton, list: &'a [T]) -> Option<&'a T> {
    list.get(usize::try_from(popup.indexOfSelectedItem()).ok()?)
}

impl AutomationSheet {
    fn days_field(&self, mtm: MainThreadMarker, chosen: &[Weekday]) -> Retained<NSSegmentedControl> {
        let names: Vec<Retained<NSString>> = weekdays().iter().map(|day| ns(day)).collect();
        // SAFETY: Without a target and an action the control sends nothing.
        let days = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&names),
                NSSegmentSwitchTracking::SelectAny,
                None,
                None,
                mtm,
            )
        };
        days.setAccessibilityLabel(Some(&ns(t("Wochentage"))));
        for (at, day) in (0..).zip(Weekday::ALL) {
            days.setSelected_forSegment(chosen.contains(&day), at);
        }
        days
    }

    /// The agents to choose from: the server's, and the draft's where it is gone from there.
    fn agents(&self) -> Vec<PromptAgent> {
        let mut agents = self.ivars().about.agents.clone();
        let kept = &self.ivars().draft.borrow().agent;
        if !agents.iter().any(|agent| agent.id == *kept) {
            agents.push(PromptAgent {
                id: kept.clone(),
                name: kept.clone(),
            });
        }
        agents
    }

    fn build(&self, mtm: MainThreadMarker, parent: &NSWindow) -> Ui {
        let draft = self.ivars().draft.borrow().clone();
        let about = &self.ivars().about;
        let choice = (self as &AnyObject, sel!(ideAutomationChoice:));
        let agents = self.agents();
        let kinds = [t("Skript"), t("Prompt an einen Agenten")];
        let mut mode_names = vec![t("Zuletzt gewählter").to_owned()];
        let modes = modes();
        mode_names.extend(modes.iter().map(|(_, name)| name.clone()));
        let mode = (draft.mode.as_ref()).and_then(|mode| modes.iter().position(|(id, _)| id == mode));
        let (text, text_scroll) = text_view(mtm, &draft.text);
        let ui = Ui {
            parent: parent.retain(),
            panel: panel(mtm),
            name: field(mtm, &draft.name, FIELD),
            place: form::popup(
                mtm,
                choice,
                about.places.iter().map(|place| &place.name),
                place_in(&about.places, |place| place.id == draft.workspace),
            ),
            kind: form::popup(mtm, choice, kinds, usize::from(draft.prompts)),
            agent: form::popup(
                mtm,
                choice,
                agents.iter().map(|agent| &agent.name),
                place_in(&agents, |agent| agent.id == draft.agent),
            ),
            mode: form::popup(mtm, choice, mode_names, mode.map_or(0, |mode| mode + 1)),
            text,
            text_note: form::note_field(mtm, "", form::WIDTH),
            again: form::switch(mtm, self, sel!(ideAutomationChoice:), draft.again_at_limit),
            every: form::popup(
                mtm,
                choice,
                Every::ALL.map(Every::words),
                place_in(&Every::ALL, |every| *every == draft.every),
            ),
            minutes: field(mtm, &draft.minutes, 80.0),
            days: self.days_field(mtm, &draft.days),
            day: form::popup(
                mtm,
                choice,
                (1..=31).map(|day: u8| day.to_string()),
                usize::from(draft.day).saturating_sub(1),
            ),
            at: time_field(mtm, draft.at),
            problem: form::problem(mtm),
            save: build::push_button(mtm, t("Sichern"), self, sel!(ideAutomationSave:)),
        };
        self.lay_out(mtm, &ui, &text_scroll);
        ui
    }

    fn lay_out(&self, mtm: MainThreadMarker, ui: &Ui, text: &NSScrollView) {
        let about = &self.ivars().about;
        let work = form::grid(
            mtm,
            &[
                Row::new(mtm, t("Name"), &ui.name),
                Row::new(mtm, t("Arbeitsbereich"), &ui.place),
                Row::new(mtm, t("Was läuft"), &ui.kind),
                Row::new(mtm, t("Agent"), &ui.agent),
                Row::new(mtm, t("Modus"), &ui.mode).detail(
                    mtm,
                    t("Fragt der Agent nach einer Erlaubnis, wartet er, bis du sie auf einem Gerät gibst."),
                ),
            ],
        );
        let again = form::grid(
            mtm,
            &[
                Row::new(mtm, t("Am Limit mit dem nächsten Abo wiederholen"), &ui.again).detail(
                    mtm,
                    t(
                        "Scheitert das Skript, weil das Abo am Limit ist, läuft es noch einmal ganz von vorn. Nur wenn der automatische Wechsel eingeschaltet ist.",
                    ),
                ),
            ],
        );
        let server_time = tf("In der Zeit des Servers, {}", &[&zone(about.offset)]);
        let schedule = form::grid(
            mtm,
            &[
                Row::new(mtm, t("Wiederholung"), &ui.every),
                Row::new(mtm, t("Minuten zwischen zwei Läufen"), &ui.minutes),
                Row::new(mtm, t("Wochentage"), &ui.days),
                Row::new(mtm, t("Tag des Monats"), &ui.day).detail(mtm, t("In kürzeren Monaten am letzten Tag.")),
                Row::new(mtm, t("Uhrzeit"), &ui.at).detail(mtm, &server_time),
            ],
        );
        set_label(&ui.save, Some(t("Sichern")));
        ui.save.setKeyEquivalent(&ns("\r"));
        let cancel = build::push_button(mtm, t("Abbrechen"), self, sel!(ideAutomationCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), &cancel, &ui.save]);
        build::fixed_width(&buttons, form::WIDTH);
        let views: Vec<Retained<NSView>> = vec![
            form::heading(mtm, &about.title),
            work,
            text.retain().into_super(),
            ui.text_note.clone().into_super().into_super(),
            again,
            form::heading(mtm, t("Zeitplan")),
            schedule,
            ui.problem.clone().into_super().into_super(),
            buttons.into_super(),
        ];
        let stack: Retained<NSStackView> = form::stack(mtm, &views);
        stack.setEdgeInsets(build::even_insets(form::MARGIN));
        ide_ui_common::scale::follow(&stack);
        ui.panel.setContentView(Some(&stack));
    }

    /// Takes the values of the sheet into the draft.
    fn take_in(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let agents = self.agents();
        let mut draft = self.ivars().draft.borrow_mut();
        draft.name = ui.name.stringValue().to_string();
        if let Some(place) = picked(&ui.place, &self.ivars().about.places) {
            draft.workspace.clone_from(&place.id);
        }
        draft.prompts = ui.kind.indexOfSelectedItem() == 1;
        if let Some(agent) = picked(&ui.agent, &agents) {
            draft.agent.clone_from(&agent.id);
        }
        let mode = usize::try_from(ui.mode.indexOfSelectedItem() - 1).ok();
        draft.mode = mode.and_then(|mode| modes().into_iter().nth(mode)).map(|(id, _)| id);
        draft.text = ui.text.string().to_string();
        draft.again_at_limit = ui.again.state() != 0;
        if let Some(every) = picked(&ui.every, &Every::ALL) {
            draft.every = *every;
        }
        draft.minutes = ui.minutes.stringValue().to_string();
        draft.days = (0..)
            .zip(Weekday::ALL)
            .filter(|(at, _)| ui.days.isSelectedForSegment(*at))
            .map(|(_, day)| day)
            .collect();
        draft.day = u8::try_from(ui.day.indexOfSelectedItem() + 1).unwrap_or(1);
        draft.at = time_of(&ui.at);
    }

    /// Shows the rows that go with the chosen kind of work and schedule.
    fn arrange(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let draft = self.ivars().draft.borrow();
        form::show(&ui.agent, draft.prompts);
        form::show(&ui.mode, draft.has_modes());
        form::show(&ui.again, !draft.prompts);
        form::show(&ui.minutes, draft.every == Every::Minutes);
        form::show(&ui.days, draft.every == Every::Day);
        form::show(&ui.day, draft.every == Every::Month);
        form::show(&ui.at, draft.every != Every::Minutes);
        let (label, note, font) = if draft.prompts {
            let note = t("Geht in einem neuen Tab des Arbeitsbereichs an den Agenten, den auch das iPhone zeigt.");
            (t("Prompt"), note, style::body())
        } else {
            let note = t(
                "Läuft im Ordner des Arbeitsbereichs mit der Umgebung der Login-Shell. Ohne eine erste Zeile wie #!/usr/bin/env python3 führt es sh aus.",
            );
            (t("Skript"), note, style::mono(style::CODE))
        };
        ui.text.setAccessibilityLabel(Some(&ns(label)));
        ide_ui_common::ui_size::set_text_font(&ui.text, &font);
        ui.text_note.setStringValue(&ns(note));
    }

    fn say(&self, problem: Option<&str>) {
        let Some(ui) = self.ivars().ui.get() else { return };
        ui.problem.setStringValue(&ns(problem.unwrap_or("")));
        form::show(&ui.problem, problem.is_some());
    }

    /// Has the server keep the automation and closes once it did.
    fn save(&self) {
        self.take_in();
        let made = self.ivars().draft.borrow().automation();
        let automation = match made {
            Ok(automation) => automation,
            Err(missing) => return self.say(Some(missing)),
        };
        self.say(None);
        self.wait(true);
        let me = Weak::from(self);
        let then = move |answer: Result<Answer, Explained>| {
            let Some(me) = me.load() else { return };
            me.wait(false);
            match answer {
                Ok(Answer::Automations(listed)) => me.close(Some(listed)),
                Ok(_) => me.close(None),
                Err(why) => me.say(Some(&why.0)),
            }
        };
        let ask = Ask::Automations(Call::Set { automation });
        host().ask_kept(&self.ivars().about.server, ask, Box::new(then));
    }

    fn wait(&self, waits: bool) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.save.setEnabled(!waits);
        }
    }

    fn close(&self, listed: Option<AutomationList>) {
        let Some(ui) = self.ivars().ui.get() else { return };
        // The window lets go of the sheet as it hears of its end.
        let me = self.retain();
        ui.parent.endSheet(&ui.panel);
        ui.panel.orderOut(None);
        (me.ivars().closed)(listed);
    }
}

fn panel(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let size = NSSize::new(form::WIDTH + 2.0 * form::MARGIN, 400.0);
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let panel = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel
}

#[cfg(feature = "selftest")]
pub(super) mod selftest_probe;
