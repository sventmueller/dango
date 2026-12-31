//! The sheet that sets up or changes a reminder or report of the central workspace.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ide_automations::words::Every;
use ide_automations::{Brief, Weekday};
use ide_central::model::plans::PlanDraft;
use ide_central::wire::{Call, CentralSources, ConnectionChoice, Plans};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSCalendar;
use objc2_ui_kit::{UIBarButtonItem, UIBarButtonSystemItem, UIColor, UINavigationController};
use splat_i18n::t;

use super::inputs::{self, Kind};
use super::now;
use super::page::{Body, Page, entry, small_title, tell};
use super::plans::zoned;
use crate::hub_link::pages::{self, Asker};
use crate::hub_model::plans::Way;
use crate::list::{ListController, Row, Screen, Section};
use crate::screen;
use crate::ui_helpers::{action, alert};

/// A page whose plans the form can change.
pub(super) trait Purpose: Body<What = Plans> {}

/// Has the server take what the form says; hears whether it did.
type Save = Box<dyn Fn(Call, Box<dyn FnOnce(bool)>)>;

struct Form {
    draft: Rc<RefCell<PlanDraft>>,
    way: Way,
    zone: Option<String>,
    /// The connections a report may read from, for their names.
    connections: RefCell<Vec<ConnectionChoice>>,
    saves: Save,
    busy: Cell<bool>,
}

#[derive(Clone)]
struct Sheet(Rc<Form>);

/// Shows the form of `draft` over `list`, whose `page` has the server take it.
pub(super) fn present<B: Purpose>(list: &ListController, page: &Page<B>, draft: PlanDraft, way: Way) {
    let mtm = list.mtm();
    let (weak, to) = (Weak::from(list), page.clone());
    let saves = move |call: Call, then: Box<dyn FnOnce(bool)>| {
        let Some(list) = weak.load() else { return };
        if !to.is_current() || to.is_busy() {
            then(false);
            let why = t("Gerade geht das nicht. Versuche es gleich noch einmal.");
            return tell(&list, t("Nicht ausgeführt"), why);
        }
        to.alter(
            &list,
            move |asker| asker.change(&call),
            move |_, _, done| then(done.is_ok()),
        );
    };
    let title = match (way, &draft.brief) {
        (Way::Agree, _) => t("Vorschlag der Zentrale prüfen"),
        (_, Some(_)) => t("Bericht der Zentrale"),
        (_, None) => t("Erinnerung"),
    };
    let sheet = Sheet(Rc::new(Form {
        draft: Rc::new(RefCell::new(draft)),
        way,
        zone: page.with(|plans| zoned(plans.offset)).flatten(),
        connections: RefCell::default(),
        saves: Box::new(saves),
        busy: Cell::new(false),
    }));
    let form = ListController::new(mtm, title, sheet.clone());
    small_title(&form);
    if !sheet.0.draft.borrow().sources().is_empty() {
        let (sheet, form) = (sheet.clone(), Weak::from(&*form));
        let read = |asker: &mut Asker<'_>| asker.read::<CentralSources>(&Call::CentralSources {});
        pages::ask(mtm, &page.at.prefix, read, move |_, found| {
            if let (Ok(found), Some(form)) = (found, form.load()) {
                sheet.0.connections.replace(found.choices);
                form.reload(false);
            }
        });
    }
    let cancel = action(&*form, |form: &ListController| {
        form.dismissViewControllerAnimated_completion(true, None)
    });
    let cancel = UIBarButtonItem::initWithBarButtonSystemItem_primaryAction(
        UIBarButtonItem::alloc(mtm),
        UIBarButtonSystemItem::Cancel,
        Some(&cancel),
    );
    form.navigationItem().setLeftBarButtonItem(Some(&cancel));
    let save = screen::bar_item(mtm, way.button(), None, true, form.hold(move |form| sheet.save(form)));
    form.navigationItem().setRightBarButtonItem(Some(&save));
    let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &form);
    // What the user wrote does not go with a swipe.
    navigation.setModalInPresentation(true);
    list.presentViewController_animated_completion(&navigation, true, None);
}

impl Screen for Sheet {
    fn load(&self, form: &ListController) {
        form.show(self.sections(form));
    }
}

impl Sheet {
    fn save(&self, form: &ListController) {
        if self.0.busy.get() {
            return;
        }
        let made = self.0.draft.borrow().automation(now());
        let automation = match made {
            Ok(automation) => automation,
            Err((_, why)) => return alert(form, t("Noch nicht vollständig"), &why),
        };
        self.0.busy.set(true);
        self.enable(form, false);
        let (sheet, weak) = (self.clone(), Weak::from(form));
        let then = move |done: bool| {
            sheet.0.busy.set(false);
            let Some(form) = weak.load() else { return };
            sheet.enable(&form, true);
            if done {
                form.dismissViewControllerAnimated_completion(true, None);
            }
        };
        (self.0.saves)(Call::SetPlan { automation }, Box::new(then));
    }

    fn enable(&self, form: &ListController, on: bool) {
        if let Some(save) = form.navigationItem().rightBarButtonItem() {
            save.setEnabled(on);
        }
    }

    /// A callback that changes the draft, and draws the form anew where the change brings other fields.
    fn on<T: 'static>(
        &self,
        form: &ListController,
        anew: bool,
        change: impl Fn(&mut PlanDraft, T) + 'static,
    ) -> impl Fn(T) + 'static {
        let (weak, draft) = (Weak::from(form), self.0.draft.clone());
        move |value| {
            change(&mut draft.borrow_mut(), value);
            if let Some(form) = weak.load().filter(|_| anew) {
                form.reload(false);
            }
        }
    }

    fn sections(&self, form: &ListController) -> Vec<Section> {
        let mtm = form.mtm();
        let draft = self.0.draft.borrow();
        let is_report = draft.brief.is_some();
        let name = inputs::line(
            mtm,
            t("Name"),
            &draft.name,
            Kind::Words,
            self.on(form, false, |draft, typed| draft.name = typed),
        );
        let asks = if is_report {
            t("Was der Bericht zusammenfasst")
        } else {
            t("Woran sie erinnert")
        };
        let text = inputs::long_text(
            mtm,
            asks,
            &draft.text,
            self.on(form, false, |draft, typed| draft.text = typed),
        );
        let what = if is_report {
            t("Der Bericht liest nur, was unten eingeschaltet ist, und geht nur an dich.").to_owned()
        } else {
            let first = t("Ohne Namen gilt der Anfang des Textes.");
            let second = t("Die Zentrale meldet sich zu dieser Zeit mit diesem Text, auch in den Ruhezeiten.");
            format!("{first}\n{second}")
        };
        let mut sections = vec![Section {
            footer: Some(what),
            rows: vec![
                Row::holding(mtm, inputs::labelled(mtm, t("Name"), &name, true)),
                Row::holding(
                    mtm,
                    Retained::into_super(Retained::into_super(Retained::into_super(text))),
                ),
            ],
            ..Section::default()
        }];
        if let Some(brief) = &draft.brief {
            sections.push(self.reads(form, brief));
        }
        sections.extend(self.when(form, &draft));
        if self.0.way == Way::Agree {
            let words = t("Mit „Bestätigen“ stimmst du allem zu, was hier steht.");
            sections.push(Section {
                footer: Some(words.to_owned()),
                ..Section::default()
            });
        }
        sections
    }

    fn reads(&self, form: &ListController, brief: &Brief) -> Section {
        let mtm = form.mtm();
        type Turn = fn(&mut Brief, bool);
        let switches: [(&str, bool, Turn); 3] = [
            (t("Stand der Projekte"), brief.projects, |brief, on| brief.projects = on),
            (
                t("Kalender und Erinnerungen dieses Macs"),
                brief.calendar,
                |brief, on| brief.calendar = on,
            ),
            (t("Freigegebene Chats"), brief.messages, |brief, on| brief.messages = on),
        ];
        let mut rows: Vec<Row> = (switches.into_iter())
            .map(|(title, on, turn)| {
                let turned = self.on(form, false, move |draft, on| {
                    if let Some(brief) = &mut draft.brief {
                        turn(brief, on);
                    }
                });
                Row {
                    accessory: Some(inputs::switch(mtm, title, on, Some(Box::new(turned)))),
                    ..Row::plain(entry(mtm, ("", &UIColor::labelColor()), title, ""))
                }
            })
            .collect();
        for (place, source) in brief.sources.iter().enumerate() {
            let connections = self.0.connections.borrow();
            let known = connections.iter().find(|choice| choice.connection == source.connection);
            let name = known.map_or(t("Verbundener Dienst"), |choice| &choice.name);
            let content = entry(mtm, ("link", &UIColor::tintColor()), name, &source.action);
            let gone = self.on(form, true, move |draft, ()| draft.remove_source(place));
            let red = UIColor::systemRedColor();
            rows.push(Row {
                swipes: vec![screen::swipe(mtm, t("Entfernen"), "trash", &red, move || gone(()))],
                ..Row::plain(content)
            });
        }
        let words = t("Weitere Dienste für einen Bericht wählst du am Mac.");
        Section {
            header: Some(t("Was der Bericht liest").to_owned()),
            footer: Some(words.to_owned()),
            rows,
        }
    }

    fn when(&self, form: &ListController, draft: &PlanDraft) -> Vec<Section> {
        let mtm = form.mtm();
        let choices: Vec<inputs::Choice> = Every::ALL
            .iter()
            .map(|every| (every.words().to_owned(), true))
            .collect();
        let chosen = Every::ALL.iter().position(|every| *every == draft.every);
        let turned = self.on(form, true, |draft, place: usize| {
            if let Some(every) = Every::ALL.get(place) {
                draft.every = *every;
            }
        });
        let mut rows = vec![Row::holding(
            mtm,
            inputs::menu(mtm, t("Wiederholung"), &choices, chosen, Some(Box::new(turned))),
        )];
        let mut footer = Vec::new();
        let at = || {
            let changed = self.on(form, false, |draft, at| draft.at = at);
            Row::holding(mtm, inputs::time(mtm, t("Uhrzeit"), draft.at, changed))
        };
        match draft.every {
            Every::Minutes => {
                let title = t("Minuten zwischen zwei Läufen");
                let changed = self.on(form, false, |draft, typed| draft.minutes = typed);
                let field = inputs::line(mtm, title, &draft.minutes, Kind::Number, changed);
                rows.push(Row::holding(mtm, inputs::labelled(mtm, title, &field, true)));
            }
            Every::Day => rows.push(at()),
            Every::Month => {
                let days: Vec<inputs::Choice> = (1..=31).map(|day| (day.to_string(), true)).collect();
                let changed = self.on(form, false, |draft, place: usize| {
                    draft.day = u8::try_from(place + 1).unwrap_or(1);
                });
                let chosen = Some(usize::from(draft.day).saturating_sub(1));
                let day = inputs::menu(mtm, t("Tag des Monats"), &days, chosen, Some(Box::new(changed)));
                rows.extend([Row::holding(mtm, day), at()]);
                footer.push(t("In kürzeren Monaten am letzten Tag.").to_owned());
            }
            Every::Once => {
                let changed = self.on(form, false, |draft, time| draft.time = time);
                rows.push(Row::holding(
                    mtm,
                    inputs::date(mtm, t("Zeitpunkt"), draft.time, changed),
                ));
            }
        }
        if draft.every != Every::Once {
            footer.extend(self.0.zone.clone());
        }
        let mut sections = vec![Section {
            header: Some(t("Wann").to_owned()),
            footer: (!footer.is_empty()).then(|| footer.join("\n")),
            rows,
        }];
        if draft.every == Every::Day {
            sections.push(self.days(form, draft, mtm));
        }
        sections
    }

    fn days(&self, form: &ListController, draft: &PlanDraft, mtm: MainThreadMarker) -> Section {
        let names = NSCalendar::currentCalendar().standaloneWeekdaySymbols();
        let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        if !names.is_empty() {
            names.rotate_left(1);
        }
        let rows = names.iter().zip(Weekday::ALL).map(|(name, day)| {
            let turn = self.on(form, true, move |draft, ()| {
                if draft.days.contains(&day) {
                    draft.days.retain(|known| *known != day);
                } else {
                    draft.days.push(day);
                    draft.days.sort_unstable_by_key(|day| day.0);
                }
            });
            Row {
                checked: draft.days.contains(&day),
                ..Row::tapped(entry(mtm, ("", &UIColor::labelColor()), name, ""), move |_| turn(()))
            }
        });
        Section {
            header: Some(t("Wochentage").to_owned()),
            rows: rows.collect(),
            ..Section::default()
        }
    }
}
