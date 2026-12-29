//! The sheet in which the user sets up a reminder or a report, changes it or agrees to a proposed one. It shows all a
//! report reads, as saving it agrees to that.

use std::cell::{Cell, OnceCell, RefCell};

use block2::RcBlock;
use ide_automations::Source;
use ide_central::wire::{Call, CentralSources, Plans};
use ide_core::explain::Explained;
use ide_ui_automation::draft::Every;
use ide_ui_automation::when::{clock_field, clock_of, days_field, days_of, time_field, time_of};
use ide_ui_common::build::{self, place_of};
use ide_ui_common::panel::announce;
use ide_ui_common::util::{guarded, ns, pin_edges, set_label};
use ide_ui_settings::form::{self, Row};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSDatePicker, NSModalResponse, NSPopUpButton, NSSegmentedControl, NSSwitch, NSTextField, NSTextView,
    NSView, NSWindow,
};
use objc2_foundation::NSObjectProtocol;
use serde_json::Value;
use splat_i18n::{t, tf};

use super::model::{Field, PlanDraft};
use crate::buttons::default_button;
use crate::host::ask;

/// The highest the part above the buttons gets before it scrolls.
const TALLEST: f64 = 560.0;
const NAME: f64 = 280.0;

/// Hears the plans once the server took the automation, or nothing where it may have kept it without running it.
pub(super) type Taken = Box<dyn Fn(Option<Plans>)>;

/// Why the sheet is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    SetUp,
    Change,
    /// The user decides on a proposal of the agent.
    Agree,
}

impl Way {
    fn button(self) -> &'static str {
        match self {
            Way::SetUp => t("Einrichten"),
            Way::Change => t("Sichern"),
            Way::Agree => t("Bestätigen"),
        }
    }
}

/// The controls the user fills in.
struct Fields {
    name: Retained<NSTextField>,
    text: Retained<NSTextView>,
    /// Whether it reads the projects, the calendar and the chats; none for a reminder.
    reads: Option<[Retained<NSSwitch>; 3]>,
    every: Retained<NSPopUpButton>,
    minutes: Retained<NSTextField>,
    days: Retained<NSSegmentedControl>,
    day: Retained<NSPopUpButton>,
    at: Retained<NSDatePicker>,
    time: Retained<NSDatePicker>,
}

struct Ui {
    window: Retained<NSWindow>,
    body: Retained<NSView>,
    save: Retained<NSButton>,
    problem: Retained<NSTextField>,
}

struct Ivars {
    way: Way,
    draft: RefCell<PlanDraft>,
    fields: RefCell<Option<Fields>>,
    /// The connected services by their ids, once they were read.
    services: RefCell<Vec<(String, String)>>,
    ui: OnceCell<Ui>,
    is_busy: Cell<bool>,
    taken: Taken,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `PlanSheet` does not implement Drop.
    /// The sheet's controls, which answer their own actions; the block of the sheet keeps it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralPlan"]
    #[ivars = Ivars]
    struct PlanSheet;

    unsafe impl NSObjectProtocol for PlanSheet {}

    impl PlanSheet {
        #[unsafe(method(idePlanChoice:))]
        fn choice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.take_in();
                self.arrange();
            });
        }

        #[unsafe(method(idePlanDropSource:))]
        fn drop_source_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(place) = place_of(sender) {
                    self.take_in();
                    self.ivars().draft.borrow_mut().remove_source(place);
                    self.draw();
                }
            });
        }

        #[unsafe(method(idePlanSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }

        #[unsafe(method(idePlanCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }
);

/// Shows the sheet on `parent` for `draft`.
pub(super) fn show(parent: &NSWindow, draft: PlanDraft, way: Way, taken: Taken) {
    let mtm = parent.mtm();
    let this = PlanSheet::alloc(mtm).set_ivars(Ivars {
        way,
        draft: RefCell::new(draft),
        fields: RefCell::default(),
        services: RefCell::default(),
        ui: OnceCell::new(),
        is_busy: Cell::default(),
        taken,
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<PlanSheet> = unsafe { msg_send![super(this), init] };
    let window = sheet.build(mtm);
    sheet.draw();
    sheet.read_services();
    if let Some(fields) = sheet.ivars().fields.borrow().as_ref() {
        window.setInitialFirstResponder(Some(&fields.name));
    }
    let kept = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &sheet;
        });
    });
    parent.beginSheet_completionHandler(&window, Some(&kept));
}

impl PlanSheet {
    fn build(&self, mtm: MainThreadMarker) -> Retained<NSWindow> {
        let save = default_button(mtm, self.ivars().way.button(), self, sel!(idePlanSave:));
        let cancel = build::push_button(mtm, t("Abbrechen"), self, sel!(idePlanCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let body = ide_ui_common::util::flipped(mtm);
        build::fixed_width(&body, form::WIDTH);
        let page = form::page(mtm, &body);
        let content = crate::sheet::framed(mtm, &page, (TALLEST, false), &[], &[&cancel, &save]);
        let window = form::sheet::window(mtm);
        window.setContentView(Some(&content));
        let _ = self.ivars().ui.set(Ui {
            window: window.clone(),
            body,
            save,
            problem: form::problem(mtm),
        });
        window
    }

    fn close(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            form::sheet::end(&ui.window);
        }
    }

    /// Reads what the connected services are called, where the report reads one.
    fn read_services(&self) {
        if self.ivars().draft.borrow().sources().is_empty() {
            return;
        }
        let me = Weak::from(self);
        ask(
            Call::CentralSources {},
            move |answer: Result<CentralSources, Explained>| {
                if let (Some(me), Ok(sources)) = (me.load(), answer) {
                    let named = sources
                        .choices
                        .into_iter()
                        .map(|choice| (choice.connection, choice.name));
                    me.ivars().services.replace(named.collect());
                    me.take_in();
                    me.draw();
                    me.point_at(Field::Name);
                }
            },
        );
    }

    fn draw(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let mtm = self.mtm();
        let fields = self.fields(mtm);
        let views = self.views(mtm, &fields, ui);
        for old in ui.body.subviews().iter() {
            old.removeFromSuperview();
        }
        let stack = form::stack(mtm, &views);
        ui.body.addSubview(&stack);
        pin_edges(&stack, &ui.body);
        self.ivars().fields.replace(Some(fields));
        self.arrange();
    }

    fn fields(&self, mtm: MainThreadMarker) -> Fields {
        let draft = self.ivars().draft.borrow();
        let choice = (self as &AnyObject, sel!(idePlanChoice:));
        let entry = |text: &str, width: f64| {
            let field = NSTextField::textFieldWithString(&ns(text), mtm);
            build::fixed_width(&field, width);
            field
        };
        let reads = draft.brief.as_ref().map(|brief| {
            [brief.projects, brief.calendar, brief.messages].map(|on| form::switch(mtm, self, sel!(idePlanChoice:), on))
        });
        let every = Every::ALL.iter().position(|every| *every == draft.every);
        Fields {
            name: entry(&draft.name, NAME),
            text: crate::memory::text_view(mtm, &draft.text),
            reads,
            every: form::popup(mtm, choice, Every::ALL.map(Every::words), every.unwrap_or(0)),
            minutes: entry(&draft.minutes, 80.0),
            days: days_field((mtm, choice), &draft.days),
            day: form::popup(
                mtm,
                choice,
                (1..=31).map(|day: u8| day.to_string()),
                usize::from(draft.day).saturating_sub(1),
            ),
            at: clock_field((mtm, choice), draft.at),
            time: time_field((mtm, choice), draft.time),
        }
    }

    fn views(&self, mtm: MainThreadMarker, fields: &Fields, ui: &Ui) -> Vec<Retained<NSView>> {
        let draft = self.ivars().draft.borrow();
        let is_report = draft.brief.is_some();
        let title = match self.ivars().way {
            Way::Agree => t("Vorschlag der Zentrale prüfen"),
            _ if is_report => t("Bericht der Zentrale"),
            _ => t("Erinnerung"),
        };
        let about = match self.ivars().way {
            Way::Agree if is_report => t(
                "Mit „Bestätigen“ stimmst du allem zu, was hier steht. Der Bericht liest nur, was unten eingeschaltet ist, und geht nur an dich.",
            ),
            _ if is_report => t("Der Bericht liest nur, was unten eingeschaltet ist, und geht nur an dich."),
            _ => t("Die Zentrale meldet sich zu dieser Zeit mit diesem Text, auch in den Ruhezeiten."),
        };
        let mut views = form::section(mtm, title, about);
        ui.problem.setHidden(ui.problem.stringValue().length() == 0);
        views.push(Retained::into_super(Retained::into_super(ui.problem.clone())));
        let name = Row::new(mtm, t("Name"), &fields.name);
        let name = if is_report {
            name
        } else {
            name.detail(mtm, t("Ohne Namen gilt der Anfang des Textes."))
        };
        views.push(form::grid(mtm, &[name]));
        views.push(form::heading(
            mtm,
            if is_report {
                t("Was der Bericht zusammenfasst")
            } else {
                t("Woran sie erinnert")
            },
        ));
        let text = crate::memory::scrolled(&fields.text);
        build::fixed_width(&text, form::WIDTH);
        views.push(text);
        if let Some([projects, calendar, messages]) = &fields.reads {
            views.push(form::heading(mtm, t("Was der Bericht liest")));
            let mut rows = vec![
                Row::new(mtm, t("Stand der Projekte"), projects),
                Row::new(mtm, t("Kalender und Erinnerungen dieses Macs"), calendar),
                Row::new(mtm, t("Freigegebene Chats"), messages),
            ];
            let sources = draft.sources().iter().enumerate();
            rows.extend(sources.map(|(place, source)| self.source(mtm, place, source)));
            views.push(form::grid(mtm, &rows));
        }
        views.push(form::heading(mtm, t("Wann")));
        views.push(form::grid(mtm, &when(mtm, fields)));
        views
    }

    fn source(&self, mtm: MainThreadMarker, place: usize, source: &Source) -> Row {
        let services = self.ivars().services.borrow();
        let name = services.iter().find(|(id, _)| *id == source.connection);
        let name = name.map_or(source.connection.as_str(), |(_, name)| name);
        let drop = build::push_button(mtm, t("Entfernen"), self, sel!(idePlanDropSource:));
        drop.setTag(place.cast_signed());
        set_label(&drop, Some(&tf("{}: {}", &[t("Entfernen"), name])));
        let fixed = source.arguments.iter().map(|(name, value)| match value {
            Value::String(text) => format!("{name}: {text}"),
            other => format!("{name}: {other}"),
        });
        let said: Vec<String> = std::iter::once(source.action.clone()).chain(fixed).collect();
        Row::new(mtm, name, &drop).detail(mtm, &said.join("\n"))
    }

    /// Shows the rows that go with the chosen schedule.
    fn arrange(&self) {
        let every = self.ivars().draft.borrow().every;
        if let Some(fields) = self.ivars().fields.borrow().as_ref() {
            form::show(&fields.minutes, every == Every::Minutes);
            form::show(&fields.days, every == Every::Day);
            form::show(&fields.day, every == Every::Month);
            form::show(&fields.at, matches!(every, Every::Day | Every::Month));
            form::show(&fields.time, every == Every::Once);
        }
    }

    fn take_in(&self) {
        let fields = self.ivars().fields.borrow();
        let Some(fields) = fields.as_ref() else { return };
        let mut draft = self.ivars().draft.borrow_mut();
        draft.name = fields.name.stringValue().to_string();
        draft.text = fields.text.string().to_string();
        if let (Some(brief), Some(reads)) = (&mut draft.brief, &fields.reads) {
            let on = |switch: &NSSwitch| form::is_on(Some(switch));
            brief.projects = on(&reads[0]);
            brief.calendar = on(&reads[1]);
            brief.messages = on(&reads[2]);
        }
        let every = usize::try_from(fields.every.indexOfSelectedItem()).ok();
        if let Some(every) = every.and_then(|place| Every::ALL.get(place)) {
            draft.every = *every;
        }
        draft.minutes = fields.minutes.stringValue().to_string();
        draft.days = days_of(&fields.days);
        draft.day = u8::try_from(fields.day.indexOfSelectedItem() + 1).unwrap_or(1);
        draft.at = clock_of(&fields.at);
        if draft.every == Every::Once {
            draft.time = time_of(&fields.time);
        }
    }

    fn save(&self) {
        if self.ivars().is_busy.get() {
            return;
        }
        self.take_in();
        let made = self.ivars().draft.borrow().automation(super::now());
        let automation = match made {
            Ok(automation) => automation,
            Err((field, why)) => {
                self.fail(&why);
                return self.point_at(field);
            }
        };
        self.set_busy(true);
        let me = Weak::from(self);
        ask(Call::SetPlan { automation }, move |answer: Result<Plans, Explained>| {
            let Some(me) = me.load() else { return };
            me.set_busy(false);
            match answer {
                Ok(plans) => {
                    me.close();
                    (me.ivars().taken)(Some(plans));
                }
                Err(why) => {
                    me.fail(&why.0);
                    (me.ivars().taken)(None);
                }
            }
        });
    }

    fn set_busy(&self, busy: bool) {
        self.ivars().is_busy.set(busy);
        if let Some(ui) = self.ivars().ui.get() {
            ui.save.setEnabled(!busy);
        }
    }

    fn fail(&self, why: &str) {
        announce(self.mtm(), why);
        if let Some(ui) = self.ivars().ui.get() {
            ui.problem.setStringValue(&ns(why));
            form::show(&ui.problem, true);
            ui.problem.scrollRectToVisible(ui.problem.bounds());
        }
    }

    /// Puts the cursor where something is missing.
    fn point_at(&self, field: Field) {
        let fields = self.ivars().fields.borrow();
        let Some((fields, ui)) = fields.as_ref().zip(self.ivars().ui.get()) else {
            return;
        };
        let control: Option<&NSView> = match field {
            Field::Name => Some(&fields.name),
            Field::Text => Some(&fields.text),
            Field::Reads => fields.reads.as_ref().map(|reads| &**reads[0] as &NSView),
            Field::Minutes => Some(&fields.minutes),
            Field::Days => Some(&fields.days),
            Field::Time => Some(&fields.time),
        };
        ui.window.makeFirstResponder(control.map(|control| control as _));
    }
}

fn when(mtm: MainThreadMarker, fields: &Fields) -> [Row; 6] {
    [
        Row::new(mtm, t("Wiederholung"), &fields.every),
        Row::new(mtm, t("Minuten zwischen zwei Läufen"), &fields.minutes),
        Row::new(mtm, t("Wochentage"), &fields.days),
        Row::new(mtm, t("Tag des Monats"), &fields.day).detail(mtm, t("In kürzeren Monaten am letzten Tag.")),
        Row::new(mtm, t("Uhrzeit"), &fields.at),
        Row::new(mtm, t("Zeitpunkt"), &fields.time),
    ]
}
