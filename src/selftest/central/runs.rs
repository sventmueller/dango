//! The automations beside the conversation in the `central` scenario: what failed says why, the filter leaves out the
//! rest, a click on a run shows its log and one on what comes its setup.

use ide_central::model::runs::Filter;
use ide_ui_central::probe as page;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::super::check;
use super::super::helpers::wait_until;
use super::drafts::{dark_picture, narrow_picture};
use super::served::{LOG, OF_PROJECT, REASON, REPORT};
use super::talk::{Stage, picture_sheet, sheet, sheet_says, sheet_view};
use crate::window::app;

fn list(at: &Stage) -> Option<Retained<NSView>> {
    crate::probe::automations_of(&at.central)
}

fn texts(at: &Stage) -> Vec<String> {
    list(at).map(|view| page::texts(&view)).unwrap_or_default()
}

fn filter(at: &Stage, filter: Filter) {
    let place = Filter::ALL.iter().position(|one| *one == filter);
    if let Some((view, place)) = list(at).zip(place) {
        page::filter(&view, place);
    }
}

pub(super) fn run(at: Stage) {
    let central = at.central.clone();
    wait_until(
        move || {
            let view = crate::probe::automations_of(&central);
            view.is_some_and(|view| page::texts(&view).iter().any(|text| text.contains(REASON)))
        },
        move |shown| {
            let said = texts(&at);
            let groups = said.iter().filter(|text| text.starts_with('#')).count();
            check(
                "beside the conversation stand the failed, the coming and the finished automations",
                shown && groups == 3,
                format!("{said:?}"),
            );
            let more = tf("Weitere Läufe: {}", &["4"]);
            check(
                "many runs of one automation stand in one line",
                said.iter().any(|text| text.contains(&more)),
                format!("{said:?}"),
            );
            at.picture("central-runs");
            dark_picture(&at, "central-runs-dark");
            let _ = narrow_picture(&at, "central-runs-narrow");
            filters(at);
        },
    );
}

fn filters(at: Stage) {
    filter(&at, Filter::Failed);
    let failed = texts(&at);
    check(
        "the filter leaves only what failed",
        failed.len() == 2 && failed.iter().any(|text| text.contains(OF_PROJECT)),
        format!("{failed:?}"),
    );
    at.picture("central-runs-failed");
    let clicked = list(&at).is_some_and(|view| page::click(&view, OF_PROJECT));
    let central = at.central.clone();
    wait_until(
        move || sheet_says(&central, LOG),
        move |shown| {
            check(
                "a click on a run shows its log and why it failed",
                clicked && shown && sheet_says(&at.central, REASON),
                "",
            );
            picture_sheet(&at.central, "central-run-log");
            if let Some(view) = sheet_view(&at.central) {
                page::press_button(&view, t("Fertig"));
            }
            let central = at.central.clone();
            wait_until(move || sheet(&central).is_none(), move |_| opens_setup(at));
        },
    );
}

fn opens_setup(at: Stage) {
    filter(&at, Filter::Upcoming);
    let clicked = list(&at).is_some_and(|view| page::click(&view, REPORT));
    let central = at.central.clone();
    wait_until(
        move || super::drafts::front_says(&central, REPORT),
        move |shown| {
            let no_sheet = sheet(&at.central).is_none();
            check(
                "a click on what comes shows its setup",
                clicked && shown && no_sheet,
                "",
            );
            filter(&at, Filter::All);
            crate::probe::stand_in_server(&app(), None);
            super::moved::run(at.of, at.c);
        },
    );
}
