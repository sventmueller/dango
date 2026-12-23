//! Asks on the window of an agent tab before something is lost.

use ide_ui_common::alert::{self, Alert, Role};
use splat_i18n::t;

use crate::tab::AgentTab;

/// Asks on the window of `tab` whether to do what `question` says loses something, with `yes` and "Abbrechen"; `then`
/// runs once the user chose `yes`.
pub(crate) fn confirm(tab: &AgentTab, question: &str, yes: &str, then: impl FnOnce(&AgentTab) + 'static) {
    ask(tab, Alert::new(tab.mtm, question).button(yes, Role::Destructive), then);
}

/// `confirm` for what loses nothing, with `detail` below the question.
pub(crate) fn confirm_showing(
    tab: &AgentTab,
    question: &str,
    detail: &str,
    yes: &str,
    then: impl FnOnce(&AgentTab) + 'static,
) {
    let alert = Alert::new(tab.mtm, question).informative(detail);
    ask(tab, alert.button(yes, Role::Plain), then);
}

fn ask(tab: &AgentTab, alert: Alert, then: impl FnOnce(&AgentTab) + 'static) {
    let Some(window) = tab.root().window() else { return };
    let me = tab.identity.weak();
    alert
        .button(t("Abbrechen"), Role::Plain)
        .sheet(&window, move |response| {
            if let (true, Some(tab)) = (alert::first(response), me.upgrade()) {
                then(&tab);
            }
        });
}

/// Shows `alert` and waits for the answer; in the self-test, the answer it set up in `state`, if any.
#[cfg(feature = "checkpoints")]
#[cfg_attr(
    not(feature = "selftest"),
    expect(unused_variables, reason = "only the self-test answers from the state")
)]
pub(crate) fn run_alert(state: &crate::State, alert: Alert) -> objc2_app_kit::NSModalResponse {
    #[cfg(feature = "selftest")]
    if let Some(answer) = crate::rewind_actions::selftest_probe::answer_from(&state.rewind_alerts, &alert) {
        return answer;
    }
    alert.run_modal()
}
