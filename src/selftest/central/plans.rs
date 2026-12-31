//! The tabs "Aufgaben" and "Automationen" in the `central` scenario: what waits, runs and is done in the projects; a
//! proposal that waits for the user, a report to read and a reminder that is due.

use ide_automations::Work;
use ide_ui_central::probe as page;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::super::check;
use super::super::helpers::wait_until;
use super::drafts::{Kept, dark_picture, front, front_says, has_button, narrow_picture};
use super::served::{DUE, OF_PROJECT, OUTPUT, PROPOSED, REPORT, TASK};
use super::talk::{Stage, picture_sheet, sheet, sheet_says, sheet_view};
use crate::window::beyond::CentralList;
use crate::window::workspaces;

fn about(title: &str, name: &str) -> String {
    tf("{}: {}", &[title, name])
}

fn press(at: &Stage, title: &str, name: &str) -> bool {
    front(at).is_some_and(|view| page::press_button(&view, &about(title, name)))
}

fn words(view: Option<objc2::rc::Retained<NSView>>) -> String {
    view.map(|view| page::words(&view)).unwrap_or_default()
}

pub(super) fn run(at: Stage, served: Kept) {
    workspaces::show_list(&at.of.a, CentralList::Tasks);
    let tasks = |central: &super::Window| {
        let view = crate::probe::view_in_front(central);
        view.map(|view| page::texts(&view)).unwrap_or_default()
    };
    let probe = at.central.clone();
    wait_until(
        move || tasks(&probe).iter().any(|text| text.contains(TASK)),
        move |shown| {
            let said = tasks(&at.central);
            check(
                "the tasks of the projects show by how they stand",
                shown && said.iter().filter(|text| text.starts_with('#')).count() == 3,
                format!("{said:?}"),
            );
            let overview = crate::probe::overview_of(&at.of.a);
            check(
                "the row of the conversation is not marked while another tab is in front",
                overview.is_some_and(|view| !page::is_talk_picked(&view)),
                "",
            );
            at.picture("central-tasks");
            let _ = narrow_picture(&at, "central-tasks-narrow");
            automations(at, served);
        },
    );
}

fn automations(at: Stage, served: Kept) {
    workspaces::show_list(&at.of.a, CentralList::Plans);
    let probe = at.central.clone();
    wait_until(
        move || front_says(&probe, OF_PROJECT),
        move |shown| {
            check(
                "the automations of the central workspace and of the projects show",
                shown && [REPORT, DUE, PROPOSED].iter().all(|name| front_says(&at.central, name)),
                words(front(&at)),
            );
            check(
                "a proposal says that it waits and has no switch, only its two ways",
                front_says(&at.central, t("Wartet auf deine Bestätigung"))
                    && has_button(&at, &about(t("Prüfen …"), PROPOSED))
                    && has_button(&at, &about(t("Verwerfen"), PROPOSED)),
                words(front(&at)),
            );
            at.picture("central-plans");
            dark_picture(&at, "central-plans-dark");
            let cut = narrow_picture(&at, "central-plans-narrow");
            check(
                "in a narrow window every text wraps or ends in an ellipsis",
                cut.is_none(),
                format!("{cut:?}"),
            );
            agree(at, served);
        },
    );
}

fn agree(at: Stage, served: Kept) {
    let pressed = press(&at, t("Prüfen …"), PROPOSED);
    let probe = at.central.clone();
    wait_until(
        move || sheet_says(&probe, "INBOX"),
        move |shown| {
            check(
                "the proposal shows all it reads before the user agrees",
                pressed && shown && served.borrow().set.is_empty(),
                words(sheet_view(&at.central)),
            );
            picture_sheet(&at.central, "central-plan-agree");
            let agreed = sheet_view(&at.central).is_some_and(|view| page::press_button(&view, t("Bestätigen")));
            let probe = at.central.clone();
            wait_until(
                move || sheet(&probe).is_none() && !front_says(&probe, t("Wartet auf deine Bestätigung")),
                move |done| {
                    let is_whole = served.borrow().set.iter().any(|set| {
                        let reads =
                            matches!(&set.work, Work::Brief(brief) if brief.sources.len() == 1 && brief.calendar);
                        reads && set.name == PROPOSED && set.on
                    });
                    check(
                        "agreeing sets the report as it was proposed",
                        agreed && done && is_whole,
                        "",
                    );
                    read(at);
                },
            );
        },
    );
}

fn read(at: Stage) {
    let pressed = press(&at, t("Lesen …"), REPORT);
    let probe = at.central.clone();
    wait_until(
        move || sheet_says(&probe, OUTPUT),
        move |shown| {
            check("a report can be read", pressed && shown, words(sheet_view(&at.central)));
            picture_sheet(&at.central, "central-plan-run");
            if let Some(view) = sheet_view(&at.central) {
                page::press_button(&view, t("Fertig"));
            }
            let probe = at.central.clone();
            wait_until(
                move || sheet(&probe).is_none(),
                move |_| {
                    let seen = !has_button(&at, &about(t("Lesen …"), REPORT));
                    check("a report that was read asks for nothing more", seen, words(front(&at)));
                    remind(at);
                },
            );
        },
    );
}

fn remind(at: Stage) {
    let pressed = press(&at, t("Erledigt"), DUE);
    let probe = at.central.clone();
    wait_until(
        move || !front_says(&probe, DUE),
        move |gone| {
            check("a reminder that is done with goes", pressed && gone, words(front(&at)));
            if let Some(view) = front(&at) {
                page::press_button(&view, t("Hinzufügen …"));
            }
            let probe = at.central.clone();
            wait_until(
                move || sheet(&probe).is_some(),
                move |_| {
                    if let Some(view) = sheet_view(&at.central) {
                        page::press_button(&view, t("Einrichten"));
                    }
                    check(
                        "a reminder without a text is not set and says why",
                        sheet_says(&at.central, t("Es fehlt noch, woran du erinnert werden willst.")),
                        words(sheet_view(&at.central)),
                    );
                    picture_sheet(&at.central, "central-reminder");
                    if let Some(view) = sheet_view(&at.central) {
                        page::press_button(&view, t("Abbrechen"));
                    }
                    let probe = at.central.clone();
                    wait_until(
                        move || sheet(&probe).is_none(),
                        move |_| {
                            super::runs::run(at);
                        },
                    );
                },
            );
        },
    );
}
