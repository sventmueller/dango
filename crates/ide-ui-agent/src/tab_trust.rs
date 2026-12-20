//! A workspace's trust in its agent tabs (E21): a note above the composer while the agent runs without the project's
//! configuration, and, once the trust changes, the session started again with what the trust now allows, continuing
//! its conversation.

use std::cell::Cell;

use ide_ui_common::workspace_host::Trust;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSColor, NSStackView};
use splat_i18n::t;

use ide_ui_common::workspace_host::Workspace;

use super::source::{Problem, Source};
use super::tab::AgentTab;
use super::target::AgentTarget;
use super::{style, ui};

/// The note above the composer while the workspace is not trusted, and whether a change of trust waits for the
/// running turn to end before the session starts again.
pub(super) struct TrustNote {
    view: Retained<NSStackView>,
    restart: Cell<bool>,
}

impl TrustNote {
    /// The note, hidden until the tab finds its workspace untrusted.
    pub(super) fn new(mtm: MainThreadMarker, target: &AgentTarget) -> TrustNote {
        let text = t(
            "Arbeitsbereich nicht vertraut: Einstellungen, Skills, Hooks und MCP-Server des Projekts sind nicht geladen.",
        );
        let color = NSColor::secondaryLabelColor();
        let icon = ui::icon(mtm, "lock.shield", text, 12.0, &color);
        let label = ui::wrapping(mtm, text, &style::chat_small(), &color, 560.0);
        let button = ui::button(mtm, t("Arbeitsbereich vertrauen"), target, sel!(ideAgentTrust:), 0);
        ui::hug(&button);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &ui::spacer(mtm), &button]);
        row.setHidden(true);
        TrustNote {
            view: row,
            restart: Cell::new(false),
        }
    }

    pub(super) fn view(&self) -> &NSStackView {
        &self.view
    }

    /// Shows the note while the agent of `tab` runs without the project's configuration: in an untrusted workspace
    /// other than the home folder, which is no project, unless the overlay offers the trust already.
    pub(super) fn show(&self, tab: &AgentTab, problem: Option<&Problem>) {
        let hidden = trusted(tab)
            || tab.cwd == ide_core::home()
            || matches!(
                problem,
                Some(Problem::Untrusted(_) | Problem::NotTrusted | Problem::TooBroad | Problem::NotRunThere)
            );
        if self.view.isHidden() != hidden {
            self.view.setHidden(hidden);
        }
    }

    /// The workspace's trust changed: the session of `tab` starts again with the configuration the trust now
    /// allows, continuing its conversation, a running turn first ending; a parked or waiting session takes the trust
    /// when it starts.
    pub(crate) fn moved(&self, tab: &AgentTab) {
        tab.refresh();
        if tab.parking.waits() {
            return;
        }
        let (running, again) = {
            let state = tab.state.borrow();
            let again =
                state.source().is_live() || matches!(state.source(), Source::Starting(_)) || state.problem().is_some();
            (state.running(), again)
        };
        if running {
            self.restart.set(true);
        } else if again {
            tab.launcher.start(tab);
        }
    }

    /// Starts the session of `tab` again once its turn ended, where a change of trust waited for that; whether it
    /// did.
    pub(super) fn restart_after_turn(&self, tab: &AgentTab) -> bool {
        if !self.restart.take() {
            return false;
        }
        tab.launcher.start(tab);
        true
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn is_shown(&self) -> bool {
        !self.view.isHidden()
    }
}

/// Whether the agent of `tab` runs with the project's configuration: its workspace is trusted, or it is a remote one
/// the user let run programs on its server.
pub(crate) fn trusted(tab: &AgentTab) -> bool {
    tab.controller.is_trusted() || crate::host::host().runs_there(&tab.cwd) == Some(true)
}

/// `problem` as `tab` shows it: where the server of a remote workspace refused for want of trust, the question whether
/// programs may run there, whose answer trusts the folder on that server (E209).
pub(crate) fn asked(tab: &AgentTab, problem: Problem) -> Problem {
    match problem {
        Problem::Untrusted(_) if crate::host::host().runs_there(&tab.cwd).is_some() => Problem::NotRunThere,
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
    if let Some(runs) = host.runs_there(&tab.cwd) {
        return (!runs).then_some(Problem::NotRunThere);
    }
    Some(if host.refuses_trust(&tab.cwd) {
        Problem::TooBroad
    } else {
        Problem::NotTrusted
    })
}
