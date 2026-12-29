//! The steps of the `connectors` scenario for an automation from a template: what it needs, a source that starts it with
//! something new, an agent that does not fit the model, the trial and the question before it is switched on.

use ide_automations::templates::Template;
use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::t;

use super::super::helpers::{alert_texts, answer_alert, no_alert, wait_until};
use super::super::{check, drawn_snapshot, give_up};
use super::automation::{has, picture};
use super::{MODEL, Project, SCENARIO};
use crate::automation as panel;

/// The template's place that takes any service.
const ANY: usize = 1;

pub(super) fn run(project: &Project, then: impl FnOnce() + 'static) {
    let project = project.clone();
    panel::add_from_template(&project);
    let seen = project.clone();
    wait_until(
        move || panel::template_is_read(&seen),
        move |read| {
            check("the sheet of templates knows what the server has", read, "");
            let Some(sheet) = panel::template_sheet(&project) else {
                return give_up(SCENARIO, "the panel offers templates");
            };
            drawn_snapshot(&sheet, "automation-template-sheet");
            panel::go_on_with_template(&project);
            let seen = project.clone();
            wait_until(
                move || panel::is_filled(&seen) && panel::knows_services(&seen),
                move |filled| places(project, filled, then),
            );
        },
    );
}

fn places(project: Project, filled: bool, then: impl FnOnce() + 'static) {
    let texts = panel::tab_texts(&project);
    let wants = Template::find("morning").and_then(|template| template.places.first());
    check(
        "the tab from a template lists the places without a source",
        filled && wants.is_some_and(|place| has(&texts, place.what())),
        format!("{texts:?}"),
    );
    panel::scroll_to_services(&project, true);
    picture(&project, "automation-template");
    panel::pick_place(&project, ANY);
    panel::pick_connection(&project, "127.0.0.1");
    let seen = project.clone();
    wait_until(
        move || panel::tick_news(&seen),
        move |offered| {
            check("a feed can start the run with something new", offered, "");
            if let Some(sheet) = panel::use_sheet(&project) {
                drawn_snapshot(&sheet, "automation-news-sheet");
            }
            panel::finish_use(&project);
            panel::pick_model(&project, MODEL);
            let texts = panel::tab_texts(&project);
            let looks = t("So oft sieht der Server nach, ob es etwas Neues gibt. Einen Agenten startet er nur dann.");
            check(
                "the schedule says how often the server looks for something new",
                has(&texts, looks),
                format!("{texts:?}"),
            );
            panel::scroll_to_services(&project, true);
            picture(&project, "automation-news");
            panel::pick_limited(&project, "Claude");
            let texts = panel::tab_texts(&project);
            check(
                "an agent that does not work with the model says so",
                has(&texts, "Claude arbeitet nur mit") || has(&texts, "Anthropic"),
                format!("{texts:?}"),
            );
            panel::scroll_to_services(&project, false);
            picture(&project, "automation-agent-unfit");
            panel::pick_limited(&project, t("Eigener Agent"));
            panel::save(&project);
            let seen = project.clone();
            wait_until(
                move || has(&panel::tab_texts(&seen), t("Eingeschaltet")),
                move |kept| trial(project, kept, then),
            );
        },
    );
}

fn trial(project: Project, kept: bool, then: impl FnOnce() + 'static) {
    check(
        "an automation from a template is kept and offers a trial",
        kept,
        format!("{:?}", panel::tab_texts(&project)),
    );
    picture(&project, "automation-trial");
    panel::turn_on(&project);
    wait_until(
        || !no_alert(),
        move |asked| {
            check(
                "switching on without a trial asks first",
                asked
                    && has(
                        &alert_texts(),
                        t(
                            "Ein Probelauf zeigt, was die Automation findet und senden würde. Gesendet wird dabei nichts.",
                        ),
                    ),
                format!("{:?}", alert_texts()),
            );
            let sheet = project.window().and_then(|window| window.attachedSheet());
            if let Some(sheet) = sheet {
                drawn_snapshot(&sheet, "automation-switch-on");
            }
            answer_alert(NSAlertSecondButtonReturn);
            wait_until(no_alert, move |_| {
                panel::show_trial(&project);
                let texts = panel::tab_texts(&project);
                check(
                    "a trial shows what it would have sent",
                    has(&texts, t("Probelauf, nicht gesendet")),
                    format!("{texts:?}"),
                );
                picture(&project, "automation-trial-result");
                then();
            });
        },
    );
}
