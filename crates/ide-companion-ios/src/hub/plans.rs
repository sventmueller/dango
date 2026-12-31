//! What the central workspace does by itself, and the automations of the projects it sees (docs/phase-43.md, E631).

use ide_automations::Automation;
use ide_automations::wire::ListedAutomation;
use ide_automations::words::{Words, zone};
use ide_central::model::plans::PlanDraft;
use ide_central::wire::{Call, Plans, ProjectPlans};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSCalendar, NSTimeZone, NSUUID};
use objc2_ui_kit::{NSObjectUIAccessibility, UIBarButtonItem, UIBarButtonSystemItem, UIColor};
use splat_i18n::{t, tf};

use super::page::{Ask, At, Body, Nothing, Page, entry, tell};
use super::plan_form::{self, Purpose};
use super::{areas, now, plan, written};
use crate::hub_model::plans::{self as model, Line, Way};
use crate::list::{ListController, Row, Section};
use crate::screen;
use crate::ui_helpers::action;

struct All;

/// How all is set up, as the page `title`.
pub(super) fn page(mtm: MainThreadMarker, title: &str, at: &At) -> Retained<ListController> {
    let (page, list) = Page::open(mtm, title, at, All);
    let add = action(&*list, move |list: &ListController| {
        let id = NSUUID::new().UUIDString().to_string().to_lowercase();
        plan_form::present(list, &page, PlanDraft::reminder(id, now()), Way::SetUp);
    });
    let add = UIBarButtonItem::initWithBarButtonSystemItem_primaryAction(
        UIBarButtonItem::alloc(mtm),
        UIBarButtonSystemItem::Add,
        Some(&add),
    );
    add.setAccessibilityLabel(Some(&crate::appearance::ns(t("Neue Erinnerung"))), mtm);
    list.navigationItem().setRightBarButtonItem(Some(&add));
    list
}

impl Purpose for All {}

/// Reads every plan, which each change of one answers, too.
pub(super) fn all() -> Ask<Plans> {
    Box::new(|asker| asker.read(&Call::Plans {}))
}

/// Runs `read` with the words for times and days.
pub(super) fn with_words<T>(read: impl FnOnce(&Words<'_>) -> T) -> T {
    let symbols = NSCalendar::currentCalendar().shortStandaloneWeekdaySymbols();
    let mut days: Vec<String> = symbols.iter().map(|day| day.to_string()).collect();
    if !days.is_empty() {
        days.rotate_left(1);
    }
    read(&Words {
        time: &|at| written(at).date,
        days: &days,
    })
}

/// Says in which zone the times are, where that is not the iPhone's.
pub(super) fn zoned(offset: i32) -> Option<String> {
    let here = NSTimeZone::localTimeZone().secondsFromGMT() / 60;
    (here != offset as isize).then(|| tf("In der Zeit des Servers, {}", &[&zone(offset)]))
}

pub(super) fn paused() -> &'static str {
    t("Die Zeitpläne der Projekte sind angehalten. Weiter geht es im Automation-Panel eines Projekts.")
}

impl Body for All {
    type What = Plans;

    fn asks(&self) -> Ask<Plans> {
        all()
    }

    fn sections(&self, page: &Page<All>, plans: &Plans, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let (proposed, own): (Vec<_>, Vec<_>) = plans.own.iter().partition(|entry| entry.waits);
        let mut sections = Vec::new();
        if !proposed.is_empty() {
            let words = t("Die Zentrale schlägt das vor. Es läuft nichts davon, bis du es gelesen und bestätigt hast.");
            sections.push(Section {
                header: Some(t("Wartet auf deine Bestätigung").to_owned()),
                footer: Some(words.to_owned()),
                rows: proposed.into_iter().map(|entry| proposal(page, entry, list)).collect(),
            });
        }
        let mut rows: Vec<Row> = own.into_iter().map(|entry| own_row(page, entry, list)).collect();
        if rows.is_empty() {
            let words = t("Noch keine. Mit dem Plus legst du eine Erinnerung an.");
            rows.push(Row::plain(entry(
                mtm,
                ("bell", &UIColor::secondaryLabelColor()),
                words,
                "",
            )));
        }
        let words = t("Laufen in der Zentrale und melden sich nur bei dir.").to_owned();
        sections.push(Section {
            header: Some(t("Berichte und Erinnerungen").to_owned()),
            footer: Some(
                [Some(words), zoned(plans.offset)]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            rows,
        });
        if !plans.templates.is_empty() {
            sections.push(templates(page, plans, list));
        }
        sections.extend(projects(page, plans, list));
        sections
    }

    fn nothing(&self) -> Nothing {
        ("clock", t("Automationen"), None)
    }
}

fn shown(list: &ListController, line: &Line) -> Retained<objc2_ui_kit::UIListContentConfiguration> {
    let tint = if line.asks {
        UIColor::systemOrangeColor()
    } else {
        UIColor::secondaryLabelColor()
    };
    entry(list.mtm(), (line.symbol, &tint), &line.name, &line.below)
}

fn proposal(page: &Page<All>, listed: &ListedAutomation, list: &ListController) -> Row {
    let line = with_words(|words| model::own(listed, words));
    let (to, automation) = (page.clone(), listed.automation.clone());
    let open = move |list: &ListController| change(list, &to, &automation, Way::Agree);
    let mut row = Row {
        opens: true,
        ..Row::tapped(shown(list, &line), open)
    };
    if page.is_current() {
        let mtm = list.mtm();
        let drop = || {
            let (page, id) = (page.clone(), listed.automation.id.clone());
            list.hold(move |list| remove(&page, list, &id, |_| {}))
        };
        let red = UIColor::systemRedColor();
        row.swipes = vec![screen::swipe(mtm, t("Verwerfen"), "trash", &red, drop())];
        row.menu = vec![screen::destructive(mtm, t("Verwerfen"), "trash", drop())];
    }
    row
}

/// Opens the form of `automation`, or says why this version has none for it.
pub(super) fn change<B: Purpose>(list: &ListController, page: &Page<B>, automation: &Automation, way: Way) {
    match model::draft(automation, way, now()) {
        Some(draft) => plan_form::present(list, page, draft, way),
        None => tell(
            list,
            &automation.name,
            t("Diese Automation stammt aus einer neueren Version und lässt sich hier nicht ändern."),
        ),
    }
}

/// Has the server drop the plan `id`.
pub(super) fn remove<B: Purpose>(
    page: &Page<B>,
    list: &ListController,
    id: &str,
    then: impl FnOnce(&ListController) + 'static,
) {
    let call = Call::RemovePlan { plan: id.to_owned() };
    page.alter(
        list,
        move |asker| asker.change(&call),
        |_, list, done| {
            if done.is_ok() {
                then(list);
            }
        },
    );
}

fn own_row(page: &Page<All>, listed: &ListedAutomation, list: &ListController) -> Row {
    let line = with_words(|words| model::own(listed, words));
    let (at, id) = (page.at.clone(), listed.automation.id.clone());
    let mut row = Row::opening(shown(list, &line), move |list| {
        Some(Retained::into_super(Retained::into_super(plan::page(
            list.mtm(),
            &at,
            &id,
        ))))
    });
    if page.is_current() {
        let mtm = list.mtm();
        let drop = || {
            let (page, listed) = (page.clone(), listed.clone());
            list.hold(move |list| plan::ask_remove(&page, list, &listed, |_| {}))
        };
        let red = UIColor::systemRedColor();
        row.swipes = vec![screen::swipe(mtm, t("Entfernen"), "trash", &red, drop())];
        if ide_central::model::plans::unseen(listed).is_some() && ide_central::model::plans::is_reminder(listed) {
            let green = UIColor::systemGreenColor();
            row.swipes.insert(
                0,
                screen::swipe(mtm, t("Erledigt"), "checkmark", &green, seen(page, listed, list)),
            );
        }
        row.menu = vec![screen::destructive(mtm, t("Entfernen"), "trash", drop())];
    }
    row
}

/// Marks what the last run of `listed` brought as seen.
pub(super) fn seen<B: Purpose>(
    page: &Page<B>,
    listed: &ListedAutomation,
    list: &ListController,
) -> impl Fn() + 'static {
    let (page, plan) = (page.clone(), listed.automation.id.clone());
    let started = ide_central::model::plans::unseen(listed).map(|run| run.started);
    list.hold(move |list| {
        let Some(started) = started else { return };
        let call = Call::SeePlan {
            plan: plan.clone(),
            started,
        };
        page.alter(list, move |asker| asker.change(&call), |_, _, _| {});
    })
}

fn templates(page: &Page<All>, plans: &Plans, list: &ListController) -> Section {
    let rows = plans.templates.iter().map(|template| {
        let sign = ("plus.circle", &*UIColor::tintColor());
        let content = entry(list.mtm(), sign, &template.name, &template.about);
        let (page, automation) = (page.clone(), template.automation.clone());
        Row {
            opens: true,
            ..Row::tapped(content, move |list| change(list, &page, &automation, Way::SetUp))
        }
    });
    Section {
        header: Some(t("Vorlagen").to_owned()),
        rows: rows.collect(),
        ..Section::default()
    }
}

fn projects(page: &Page<All>, plans: &Plans, list: &ListController) -> Vec<Section> {
    let mtm = list.mtm();
    let section = |project: &ProjectPlans| {
        let rows = project.automations.iter().map(|listed| {
            let line = with_words(|words| model::of_project(listed, plans.paused, words));
            let (at, place) = (page.at.clone(), model::place(&project.project, &listed.automation));
            Row {
                opens: true,
                ..Row::tapped(shown(list, &line), move |list| areas::go(list, &at, &place))
            }
        });
        Section {
            header: Some(project.project.name.clone()),
            footer: plans.paused.then(|| paused().to_owned()),
            rows: rows.collect(),
        }
    };
    let with_some = plans.projects.iter().filter(|project| !project.automations.is_empty());
    let sections: Vec<Section> = with_some.map(section).collect();
    if !sections.is_empty() {
        return sections;
    }
    let words = t("In den Projekten, die die Zentrale sieht, ist keine Automation eingerichtet.");
    vec![Section {
        header: Some(t("Projekte").to_owned()),
        rows: vec![Row::plain(entry(mtm, ("", &UIColor::secondaryLabelColor()), words, ""))],
        ..Section::default()
    }]
}
