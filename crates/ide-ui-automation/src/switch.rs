//! Switching an automation on: one that uses connected services asks first where no run of it ended well yet, as nobody
//! saw what it does (docs/phase-42.md, E619).

use ide_automations::wire::Call;
use ide_automations::{Automation, Work};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::workspace_host::Workspace;
use objc2_app_kit::NSAlertThirdButtonReturn;
use splat_i18n::{t, tf};

use crate::host::{Answer, Place, host};
use crate::model::tried;

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    Switch,
    Trial,
    Nothing,
}

/// What a trial of `work` does.
fn trial_words(work: &Work) -> &'static str {
    match work {
        Work::Session(_) => session_trial_words(),
        _ => t("Ein Probelauf zeigt, was die Automation findet und senden würde. Gesendet wird dabei nichts."),
    }
}

pub(crate) fn session_trial_words() -> &'static str {
    t(
        "Ein Probelauf zeigt, was die Schritte nach dem Lauf senden würden, und sendet es nicht. Der Agent selbst arbeitet dabei wie sonst.",
    )
}

/// Finds out whether `automation` may be switched `on` as it is, or what the user wants instead.
pub(crate) fn ask(
    window: Workspace,
    place: &Place,
    automation: &Automation,
    on: bool,
    then: impl FnOnce(Chosen) + 'static,
) {
    if !on || automation.work.services().is_none() {
        return then(Chosen::Switch);
    }
    let name = automation.name.clone();
    let shows = trial_words(&automation.work);
    let heard = move |answer: Result<Answer, Explained>| {
        if matches!(&answer, Ok(Answer::Runs(listed)) if tried(&listed.runs)) {
            return then(Chosen::Switch);
        }
        let Some(parent) = window.window() else {
            return then(Chosen::Nothing);
        };
        Alert::new(window.mtm(), &tf("„{}“ ohne Probelauf einschalten?", &[&name]))
            .informative(shows)
            .button(t("Probelauf starten"), Role::Plain)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .button(t("Einschalten"), Role::Plain)
            .sheet(&parent, move |response| {
                then(if first(response) {
                    Chosen::Trial
                } else if response == NSAlertThirdButtonReturn {
                    Chosen::Switch
                } else {
                    Chosen::Nothing
                });
            });
    };
    let id = automation.id.clone();
    host().ask(place, Call::Runs { id }, Box::new(heard));
}
