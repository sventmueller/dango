//! The steps of the `connectors` scenario for an automation that uses the connected service: a source strangers can
//! write to, a step after the run, and the user's agreement where it waits for one.

use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::t;

use super::super::helpers::{alert_texts, answer_alert, no_alert, wait_until};
use super::super::{check, drawn_snapshot, give_up, snapshot};
use super::{MODEL, Project, SCENARIO};
use crate::automation as panel;
use crate::window::Panel;

const NAME: &str = "Notizen zusammenfassen";
const TEXT: &str = "Fasse zusammen, was seit gestern neu ist, und nenne nur, was eine Antwort braucht.";

pub(super) fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|text| text.contains(words))
}

pub(super) fn picture(project: &Project, name: &str) {
    if let Some(window) = project.window() {
        snapshot(&window, name);
    }
}

/// Sets the automation up in the window of `project` and goes on with `then`.
pub(super) fn run(project: &Project, then: impl FnOnce() + 'static) {
    project.sidebar().activate_panel(Panel::Automation);
    let (seen, project) = (project.clone(), project.clone());
    wait_until(
        move || has(&panel::panel_texts(&seen), t("Keine Automation")),
        move |_| {
            panel::add(&project);
            let seen = project.clone();
            wait_until(
                move || panel::is_filled(&seen),
                move |filled| {
                    let took = panel::fill_connected(&project, NAME, TEXT);
                    check("the tab offers work with connected services", filled && took, "");
                    let seen = project.clone();
                    wait_until(move || panel::knows_services(&seen), move |_| source(project, then));
                },
            );
        },
    );
}

fn source(project: Project, then: impl FnOnce() + 'static) {
    check(
        "the tab offers the server's model",
        panel::pick_model(&project, MODEL),
        "",
    );
    panel::add_use(&project, false);
    let seen = project.clone();
    wait_until(
        move || panel::type_argument(&seen, "list", "work"),
        move |offered| {
            check("a source has a field for each of its arguments", offered, "");
            if let Some(sheet) = panel::use_sheet(&project) {
                drawn_snapshot(&sheet, "automation-source-sheet");
            }
            panel::finish_use(&project);
            let words =
                t("Hier können Fremde schreiben. Der Agent sieht deshalb von jedem Eintrag nur eine Zusammenfassung.");
            let texts = panel::tab_texts(&project);
            check(
                "a new source says at once what it reads and who can write there",
                has(&texts, words) && !has(&texts, "read_note"),
                format!("{texts:?}"),
            );
            let seen = project.clone();
            wait_until(
                move || has(&panel::tab_texts(&seen), words),
                move |told| {
                    check(
                        "a source strangers can write to says that the agent sees a summary alone",
                        told,
                        format!("{:?}", panel::tab_texts(&project)),
                    );
                    panel::add_use(&project, true);
                    step(project, then);
                },
            );
        },
    );
}

fn step(project: Project, then: impl FnOnce() + 'static) {
    let seen = project.clone();
    wait_until(
        move || panel::type_argument(&seen, "tags", "daily, team"),
        move |offered| {
            panel::type_argument(&project, "list", "team");
            panel::type_argument(&project, "extra", "daily");
            panel::finish_use(&project);
            let refused = panel::use_sheet(&project).is_some();
            check(
                "a step with an argument that is no JSON is refused in its sheet",
                offered && refused,
                "",
            );
            if let Some(sheet) = panel::use_sheet(&project) {
                drawn_snapshot(&sheet, "automation-step-sheet");
            }
            panel::type_argument(&project, "extra", "{\"from\": \"home\"}");
            panel::finish_use(&project);
            let texts = panel::tab_texts(&project);
            check(
                "the tab lists the step with what the user fixed",
                panel::use_sheet(&project).is_none() && has(&texts, "list: team") && has(&texts, "tags: daily, team"),
                format!("{texts:?}"),
            );
            panel::scroll_to_services(&project, false);
            picture(&project, "automation-services");
            let beforehand = t("Die Quellen werden vor dem Lauf gelesen, nur mit den Angaben, die du festlegst.");
            let own = !has(&panel::tab_texts(&project), beforehand);
            let picked = panel::pick_limited(&project, "Codex");
            check(
                "another agent than the app's own says that the sources are read beforehand",
                own && picked && has(&panel::tab_texts(&project), beforehand),
                "",
            );
            picture(&project, "automation-services-agent");
            panel::pick_limited(&project, t("Eigener Agent"));
            panel::scroll_to_services(&project, true);
            picture(&project, "automation-services-below");
            panel::save(&project);
            let seen = project.clone();
            wait_until(
                move || has(&panel::panel_texts(&seen), NAME),
                move |kept| waiting(project, kept, then),
            );
        },
    );
}

fn waiting(project: Project, kept: bool, then: impl FnOnce() + 'static) {
    check(
        "the server keeps an automation with connected services",
        kept,
        format!("{:?}", panel::tab_texts(&project)),
    );
    panel::scroll_to_services(&project, false);
    panel::mark_waiting(&project, NAME);
    let words = t("Wartet auf deine Bestätigung");
    let seen = project.clone();
    wait_until(
        move || has(&panel::tab_texts(&seen), words) && has(&panel::panel_texts(&seen), words),
        move |shown| {
            check(
                "an automation that waits for the user says so in tab and panel",
                shown,
                format!("{:?}", panel::panel_texts(&project)),
            );
            picture(&project, "automation-waiting");
            agreeing(project, then);
        },
    );
}

fn agreeing(project: Project, then: impl FnOnce() + 'static) {
    if !panel::agree(&project) {
        return give_up(SCENARIO, "the panel lets the user agree");
    }
    wait_until(
        || !no_alert(),
        move |asked| {
            let texts = alert_texts();
            check(
                "agreeing in the panel names what the automation does first",
                asked && has(&texts, NAME),
                format!("{texts:?}"),
            );
            let sheet = project.window().and_then(|window| window.attachedSheet());
            if let Some(sheet) = sheet {
                drawn_snapshot(&sheet, "automation-consent");
            }
            answer_alert(NSAlertSecondButtonReturn);
            wait_until(no_alert, move |_| then());
        },
    );
}
