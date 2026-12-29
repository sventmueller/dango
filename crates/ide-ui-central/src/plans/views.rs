//! What the tab shows, section by section.

use ide_automations::wire::ListedAutomation;
use ide_central::wire::Plans;
use ide_ui_automation::model::Words;
use ide_ui_automation::when::{day_and_time, weekdays};
use ide_ui_common::style::space;
use ide_ui_common::util::{item, ns, separator, set_label, set_target, symbol};
use ide_ui_common::{build, paint};
use ide_ui_settings::form::{self, Row};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, Message, sel};
use objc2_app_kit::{NSButton, NSImageView, NSPopUpButton, NSUserInterfaceItemIdentification, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::{PlansView, model};
use crate::buttons::prominent;
use crate::host::host;

type Views = Vec<Retained<NSView>>;

/// The identifier of the control by which the row of the own automation `plan` is found.
pub(super) fn row_id(plan: &str) -> String {
    format!("central.plan.{plan}")
}

pub(super) fn find(view: &NSView, id: &str) -> Option<Retained<NSView>> {
    if view.identifier().is_some_and(|own| own.to_string() == id) {
        return Some(view.retain());
    }
    view.subviews().iter().find_map(|part| find(&part, id))
}

pub(super) fn of(view: &PlansView) -> Views {
    let mtm = view.mtm();
    let mut views = Vec::new();
    if let Some(why) = &*view.ivars().problem.borrow() {
        let problem = form::problem(mtm);
        problem.setStringValue(&ns(why));
        problem.setHidden(false);
        views.push(Retained::into_super(Retained::into_super(problem)));
    }
    if let Some(away) = host().away() {
        let own = t("Sobald der Server wieder da ist, stehen hier die Automationen.");
        views.extend(crate::away::notes(mtm, &away, own, (view, sel!(idePlanServers:))));
        return views;
    }
    let plans = view.ivars().plans.borrow();
    let Some(plans) = plans.as_ref() else {
        if views.is_empty() {
            views.push(form::note(mtm, t("Die Automationen werden gelesen …")));
        }
        return views;
    };
    let days = weekdays();
    let words = Words {
        time: &day_and_time,
        days: &days,
    };
    views.extend(proposed(view, plans, &words));
    views.extend(own(view, plans, &words));
    views.extend(offered(view, plans));
    views.extend(projects(view, plans, &words));
    views
}

fn button(view: &PlansView, title: &str, about: &str, action: Sel, place: usize) -> Retained<NSButton> {
    let button = build::push_button(view.mtm(), title, view, action);
    button.setTag(place.cast_signed());
    set_label(&button, Some(&tf("{}: {}", &[title, about])));
    button
}

/// What waits for the user's yes.
fn proposed(view: &PlansView, plans: &Plans, words: &Words) -> Views {
    let mtm = view.mtm();
    let waiting = plans.own.iter().enumerate().filter(|(_, entry)| entry.waits);
    let rows: Vec<Row> = waiting
        .map(|(place, entry)| {
            let name = &entry.automation.name;
            let drop = button(view, t("Verwerfen"), name, sel!(idePlanRemove:), place);
            let agree = button(view, t("Prüfen …"), name, sel!(idePlanChange:), place);
            prominent(&agree);
            let ways = build::row(mtm, space::M, &[&drop, &agree]);
            ways.setIdentifier(Some(&ns(&row_id(&entry.automation.id))));
            let mark = NSImageView::new(mtm);
            let says = ide_ui_automation::model::waits();
            mark.setImage(symbol("hand.raised", says).as_deref());
            mark.setContentTintColor(Some(&paint::orange()));
            let detail = format!("{says}\n{}", model::proposes(&entry.automation, words));
            Row::group(mtm, name, &ways, &agree).before(&mark).detail(mtm, &detail)
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let mut views = form::section(
        mtm,
        t("Wartet auf deine Bestätigung"),
        t("Die Zentrale schlägt das vor. Es läuft nichts davon, bis du es gelesen und bestätigt hast."),
    );
    views.push(form::wrapping_grid(mtm, &rows));
    views
}

fn own(view: &PlansView, plans: &Plans, words: &Words) -> Views {
    let mtm = view.mtm();
    let mut views = form::section(
        mtm,
        t("Berichte und Erinnerungen"),
        t("Laufen in der Zentrale und melden sich nur bei dir."),
    );
    let set = plans.own.iter().enumerate().filter(|(_, entry)| !entry.waits);
    let mut rows: Vec<Row> = set.map(|(place, entry)| own_row(view, place, entry, words)).collect();
    let add = build::push_button(mtm, t("Hinzufügen …"), view, sel!(idePlanRemind:));
    rows.push(Row::new(mtm, t("Neue Erinnerung"), &add));
    views.push(form::wrapping_grid(mtm, &rows));
    views
}

fn own_row(view: &PlansView, place: usize, entry: &ListedAutomation, words: &Words) -> Row {
    let mtm = view.mtm();
    let automation = &entry.automation;
    let switch = form::switch(mtm, view, sel!(idePlanSwitch:), automation.on);
    switch.setTag(place.cast_signed());
    set_label(&switch, Some(&automation.name));
    let more = more(view, entry);
    let ways = build::row(mtm, space::M, &[]);
    if model::unseen(entry).is_some() {
        let (title, action) = if model::is_reminder(entry) {
            (t("Erledigt"), sel!(idePlanSeen:))
        } else {
            (t("Lesen …"), sel!(idePlanRead:))
        };
        ways.addArrangedSubview(&button(view, title, &automation.name, action, place));
    }
    ways.addArrangedSubview(&more);
    ways.addArrangedSubview(&switch);
    ways.setIdentifier(Some(&ns(&row_id(&automation.id))));
    Row::group(mtm, &automation.name, &ways, &switch).detail(mtm, &model::below(entry, words))
}

/// The pull-down with the rest of what can be done with `entry`.
fn more(view: &PlansView, entry: &ListedAutomation) -> Retained<NSPopUpButton> {
    let mtm = view.mtm();
    let more = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(44.0, 24.0)),
        true,
    );
    more.setAutoenablesItems(false);
    let words = tf("Aktionen für {}", &[&entry.automation.name]);
    more.setToolTip(Some(&ns(&words)));
    set_label(&more, Some(&words));
    let Some(menu) = more.menu() else { return more };
    let picture = item(mtm, "", None, "");
    picture.setImage(symbol("ellipsis.circle", &words).as_deref());
    menu.addItem(&picture);
    let add = |title: &str, action: Sel, can: bool| {
        let way = item(mtm, title, Some(action), "");
        set_target(&way, view);
        // SAFETY: Any object may be represented; the action reads it back as the string it is.
        unsafe { way.setRepresentedObject(Some(&ns(&entry.automation.id))) };
        way.setEnabled(can);
        menu.addItem(&way);
    };
    let runs = entry.last.as_ref().is_some_and(ide_automations::Run::is_running);
    add(t("Jetzt ausführen"), sel!(idePlanRun:), !runs);
    if !model::is_reminder(entry) {
        add(
            t("Letztes Ergebnis …"),
            sel!(idePlanRead:),
            entry.last.is_some() && !runs,
        );
    }
    add(t("Ändern …"), sel!(idePlanChange:), true);
    menu.addItem(&separator(mtm));
    add(t("Entfernen …"), sel!(idePlanRemove:), true);
    more
}

/// The reports that can be set up with one step.
fn offered(view: &PlansView, plans: &Plans) -> Views {
    let mtm = view.mtm();
    let rows: Vec<Row> = (plans.templates.iter().enumerate())
        .map(|(place, template)| {
            let set_up = button(view, t("Einrichten …"), &template.name, sel!(idePlanTemplate:), place);
            Row::new(mtm, &template.name, &set_up).detail(mtm, &template.about)
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    vec![form::heading(mtm, t("Vorlagen")), form::wrapping_grid(mtm, &rows)]
}

fn projects(view: &PlansView, plans: &Plans, words: &Words) -> Views {
    let mtm = view.mtm();
    let mut views = Vec::new();
    if plans.projects.is_empty() {
        views.push(form::heading(mtm, t("Projekte")));
        views.push(form::note(
            mtm,
            t("In den Projekten, die die Zentrale sieht, ist keine Automation eingerichtet."),
        ));
        return views;
    }
    let mut place = 0;
    for (at, project) in plans.projects.iter().enumerate() {
        views.push(form::heading(mtm, &project.project.name));
        if at == 0 && plans.paused {
            views.push(form::note(
                mtm,
                t("Die Zeitpläne der Projekte sind angehalten. Weiter geht es im Automation-Panel eines Projekts."),
            ));
        }
        let rows: Vec<Row> = (project.automations.iter())
            .map(|entry| {
                let name = &entry.automation.name;
                let open = button(view, t("Öffnen"), name, sel!(idePlanOpen:), place);
                place += 1;
                let detail = model::below_in_project(entry, plans.paused, words);
                Row::new(mtm, name, &open).detail(mtm, &detail)
            })
            .collect();
        views.push(form::wrapping_grid(mtm, &rows));
    }
    views
}
