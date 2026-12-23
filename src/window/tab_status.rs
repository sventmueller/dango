//! How a tab shows the state of its document, such as an agent's turn: the colour of its dot and what the dot means.

use ide_ui_common::workspace_host::AgentStatus;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;
use splat_i18n::t;

/// The colour of the dot for `status`: green while it runs, red while it waits for the user or failed; none where the
/// tab shows no dot, as for a turn that ended elsewhere, of which Dango tells with a notification.
pub(crate) fn colour(status: AgentStatus) -> Option<Retained<NSColor>> {
    match status {
        AgentStatus::Running => Some(NSColor::systemGreenColor()),
        AgentStatus::Waiting | AgentStatus::Failed => Some(NSColor::systemRedColor()),
        AgentStatus::Idle | AgentStatus::Attention => None,
    }
}

/// What the dot for `status` means, for VoiceOver, which cannot tell the red ones apart by their colour.
pub(super) fn words(status: AgentStatus) -> Option<&'static str> {
    match status {
        AgentStatus::Running => Some(t("Arbeitet")),
        AgentStatus::Waiting => Some(t("Wartet auf dich")),
        AgentStatus::Failed => Some(t("Fehlgeschlagen")),
        AgentStatus::Idle | AgentStatus::Attention => None,
    }
}

/// The status a tab shows of its documents' `statuses`: the first that has a dot.
pub(super) fn first_shown(statuses: impl IntoIterator<Item = AgentStatus>) -> Option<AgentStatus> {
    statuses.into_iter().find(|status| words(*status).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [AgentStatus; 5] = [
        AgentStatus::Idle,
        AgentStatus::Running,
        AgentStatus::Waiting,
        AgentStatus::Failed,
        AgentStatus::Attention,
    ];

    #[test]
    fn a_failed_agent_does_not_say_it_waits_though_both_are_red() {
        assert_eq!(colour(AgentStatus::Failed), colour(AgentStatus::Waiting));
        assert_eq!(words(AgentStatus::Failed), Some(t("Fehlgeschlagen")));
        assert_eq!(words(AgentStatus::Waiting), Some(t("Wartet auf dich")));
    }

    #[test]
    fn a_working_agent_has_a_green_dot_one_that_waits_a_red_one_and_a_resting_one_none() {
        assert_eq!(colour(AgentStatus::Running), Some(NSColor::systemGreenColor()));
        assert_eq!(colour(AgentStatus::Waiting), Some(NSColor::systemRedColor()));
        assert_eq!(colour(AgentStatus::Idle), None);
    }

    #[test]
    fn every_dot_has_words() {
        for status in ALL {
            assert_eq!(colour(status).is_some(), words(status).is_some(), "{status:?}");
        }
    }

    #[test]
    fn a_tab_shows_its_first_document_with_a_dot() {
        use AgentStatus::{Attention, Failed, Idle, Running};
        assert_eq!(first_shown([Idle, Attention, Failed, Running]), Some(Failed));
        assert_eq!(first_shown([Idle, Attention]), None);
    }
}
