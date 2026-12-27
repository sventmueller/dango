//! A workspace's trust in its agent tabs (E21): whether the agent runs with the project's configuration, and, once the trust changes, the session started again with what the trust now allows, continuing
//! its conversation.

use ide_ui_common::workspace_host::Trust;
use ide_ui_common::workspace_host::Workspace;

use super::model::restart::RestartDue;
use super::source::Problem;
use super::tab::AgentTab;

/// Whether the note shows in `tab`: its agent runs without the project's configuration, in an untrusted workspace other
/// than the home folder, which is no project, unless the overlay for `problem` offers the trust already.
pub(super) fn wants_note(tab: &AgentTab, problem: Option<&Problem>) -> bool {
    !(tab.place.workspace().shows_trusted()
        || crate::host::host().runs_there(tab.cwd()) == Some(true)
        || tab.cwd() == ide_core::home()
        || matches!(
            problem,
            Some(Problem::Untrusted(_) | Problem::NotTrusted | Problem::TooBroad | Problem::NotRunThere)
        ))
}

/// The workspace is trusted now: a session of `tab` launched without that trust starts again with the configuration it
/// allows, continuing its conversation, a running turn first ending; a parked or waiting session takes the trust when
/// it starts.
pub(crate) fn moved(tab: &AgentTab) {
    tab.refresh();
    if tab.parking.waits() {
        return;
    }
    let due = tab.state.borrow().trust_due(tab.launcher.restricted.get());
    match due {
        RestartDue::Now => tab.launcher.start(tab),
        RestartDue::AfterTurn => tab.launcher.restart_after_turn(),
        RestartDue::Never => {}
    }
}

/// [`trusted`] as the start of `tab` settled it, which [`moved`] goes by later; the server holds it against the trust as
/// it is by then.
pub(crate) fn launches_trusted(tab: &AgentTab) -> bool {
    !tab.launcher.restricted.get()
}

/// Whether the agent of `tab` runs with the project's configuration: its workspace is trusted, or it is a remote one
/// the user let run programs on its server.
pub(crate) fn trusted(tab: &AgentTab) -> bool {
    tab.place.workspace().is_trusted() || crate::host::host().runs_there(tab.cwd()) == Some(true)
}

/// `problem` as `tab` shows it: where the server of a remote workspace refused for want of trust, the question whether
/// programs may run there, whose answer trusts the folder on that server.
pub(crate) fn asked(tab: &AgentTab, problem: Problem) -> Problem {
    match problem {
        Problem::Untrusted(_) if crate::host::host().runs_there(tab.cwd()).is_some() => Problem::NotRunThere,
        problem => problem,
    }
}

/// What keeps the session of `tab` in `controller` from starting where the app starts no agent in a folder the user
/// does not trust: the folder is not trusted, too broad to trust, or a remote workspace's not yet let run there.
pub(super) fn refused(tab: &AgentTab, controller: &Workspace) -> Option<Problem> {
    let host = crate::host::host();
    if host.starts_untrusted() || controller.is_trusted() {
        return None;
    }
    if let Some(runs) = host.runs_there(tab.cwd()) {
        return (!runs).then_some(Problem::NotRunThere);
    }
    Some(if host.refuses_trust(tab.cwd()) {
        Problem::TooBroad
    } else {
        Problem::NotTrusted
    })
}
