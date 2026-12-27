//! Going on with another account once the plan of a tab's account is used up.

use std::time::SystemTime;

use ide_thread::{RateLimit, UserMessage};
use splat_i18n::{t, tf};

use crate::host::LimitReached;
use crate::tab::AgentTab;
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadMarker;

/// The question before the user turns the switch at a limit on, with what the providers' terms say of it; its first
/// button turns it on.
pub fn about_switching(mtm: MainThreadMarker) -> Alert {
    Alert::new(mtm, t("Abo am Limit automatisch wechseln?"))
        .informative(t("Erreicht ein Abo sein Limit, arbeiten laufende und neue Sitzungen mit dem nächsten freien Abo desselben Agenten weiter, nie mit einem API-Schlüssel. Die Nutzungsbedingungen von OpenAI untersagen, Limits zu umgehen; auch andere Anbieter können Konten dafür sperren."))
        .button(t("Einschalten"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
}

/// The limit that refused the last turn of `tab`.
fn refused(tab: &AgentTab) -> Option<RateLimit> {
    let limits = tab.launcher.limits.borrow();
    ide_session::limit::refused_by(tab.state.borrow().thread(), &limits)
}

/// Whether `tab` rests because the plan of its account is used up, until the limit starts over.
pub(crate) fn rests_at_one(tab: &AgentTab) -> bool {
    !tab.state.borrow().running()
        && refused(tab).is_some_and(|limit| limit.resets_at.is_none_or(|resets| resets > SystemTime::now()))
}

/// Switches the account where the turn of `tab` that just ended was refused by its plan's limit and the user wants
/// that: the agent is then asked to go on, before what waits in the queue; whether the session has to start again.
pub(crate) fn switch(tab: &AgentTab) -> bool {
    let reached = {
        let refused = refused(tab);
        let runs_with = tab.launcher.runs_with.borrow().clone();
        refused.zip(runs_with).map(|(limit, (harness, account))| LimitReached {
            harness,
            account,
            resets: limit.resets_at,
        })
    };
    let Some(name) = reached.and_then(|reached| crate::host::host().limit_reached(&reached)) else {
        return false;
    };
    tab.state.borrow_mut().enqueue_first(UserMessage {
        text: t("Mach dort weiter, wo du unterbrochen wurdest.").to_owned(),
        ..UserMessage::default()
    });
    tab.refresh_queue();
    use ide_ui_common::workspace_host::Notices;
    tab.place
        .workspace()
        .show_notice(&tf("Limit erreicht, weiter mit dem Konto „{}“", &[&name]));
    true
}
