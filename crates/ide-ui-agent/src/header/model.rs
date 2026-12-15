//! How the head's buttons look for the session's state, without the views.

use super::Remote;
use crate::work::Tally;

/// The tint of a button in the head, before it becomes a system colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tint {
    Secondary,
    Accent,
    Warning,
}

/// The symbol and tint of the Remote Control button; none while it hides.
pub(crate) fn remote_look(remote: &Remote) -> Option<(&'static str, Tint)> {
    match remote {
        Remote::Hidden => None,
        Remote::Off => Some(("iphone", Tint::Secondary)),
        Remote::Connecting | Remote::Moving => Some(("iphone.radiowaves.left.and.right", Tint::Secondary)),
        Remote::Connected => Some(("iphone.radiowaves.left.and.right", Tint::Accent)),
        Remote::Failed(_) => Some(("iphone.slash", Tint::Warning)),
    }
}

/// What the tooltip of a work button says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkTip {
    /// The agent reports no such work.
    Silent,
    NoneYet,
    /// How many run and how many ended.
    Counts,
}

/// How a work button looks for its `tally`, `silent` when the agent reports no such work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkLook {
    pub(crate) tip: WorkTip,
    pub(crate) enabled: bool,
    /// Whether it shows in the accent colour, as while something runs.
    pub(crate) accent: bool,
}

impl WorkLook {
    pub(crate) fn of(tally: Tally, silent: bool) -> WorkLook {
        let tip = if silent {
            WorkTip::Silent
        } else if tally.listed == 0 {
            WorkTip::NoneYet
        } else {
            WorkTip::Counts
        };
        WorkLook {
            tip,
            enabled: !silent && tally.listed > 0,
            accent: !silent && tally.running > 0,
        }
    }
}

/// The symbol of a toggle button in the head, filled while it is on.
pub(crate) fn toggled(symbol: &'static str, filled: &'static str, on: bool) -> (&'static str, Tint) {
    if on {
        (filled, Tint::Accent)
    } else {
        (symbol, Tint::Secondary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_session::RemoteControl;

    #[test]
    fn remote_control_that_was_taken_by_another_app_shows_as_failed_with_its_reason() {
        let taken = Remote::of(&RemoteControl::Taken("busy".into()));
        assert_eq!(taken, Remote::Failed("busy".into()));
        assert_eq!(remote_look(&taken), Some(("iphone.slash", Tint::Warning)));
    }

    #[test]
    fn remote_control_hides_only_where_the_agent_offers_none() {
        assert_eq!(remote_look(&Remote::of(&RemoteControl::Unavailable)), None);
        for remote in [
            RemoteControl::Off,
            RemoteControl::Connecting,
            RemoteControl::Connected("page".into()),
            RemoteControl::Failed("why".into()),
        ] {
            assert!(remote_look(&Remote::of(&remote)).is_some(), "{remote:?}");
        }
    }

    #[test]
    fn only_a_connected_remote_control_shows_in_the_accent_colour() {
        let connected = Remote::of(&RemoteControl::Connected("page".into()));
        assert_eq!(remote_look(&connected).map(|(_, tint)| tint), Some(Tint::Accent));
        for remote in [Remote::Off, Remote::Connecting, Remote::Moving] {
            assert_eq!(
                remote_look(&remote).map(|(_, tint)| tint),
                Some(Tint::Secondary),
                "{remote:?}"
            );
        }
    }

    #[test]
    fn a_work_button_opens_once_the_session_listed_something() {
        let none = WorkLook::of(Tally::default(), false);
        assert_eq!((none.tip, none.enabled, none.accent), (WorkTip::NoneYet, false, false));
        let ended = Tally {
            running: 0,
            ended: 2,
            listed: 2,
        };
        let look = WorkLook::of(ended, false);
        assert_eq!((look.tip, look.enabled, look.accent), (WorkTip::Counts, true, false));
    }

    #[test]
    fn a_work_button_shows_running_work_in_the_accent_colour() {
        let running = Tally {
            running: 1,
            ended: 0,
            listed: 1,
        };
        assert!(WorkLook::of(running, false).accent);
    }

    #[test]
    fn an_agent_that_reports_no_work_keeps_the_button_closed_whatever_it_lists() {
        let running = Tally {
            running: 3,
            ended: 1,
            listed: 4,
        };
        let look = WorkLook::of(running, true);
        assert_eq!((look.tip, look.enabled, look.accent), (WorkTip::Silent, false, false));
    }

    #[test]
    fn a_toggle_fills_its_symbol_and_takes_the_accent_while_on() {
        assert_eq!(
            toggled("bookmark", "bookmark.fill", true),
            ("bookmark.fill", Tint::Accent)
        );
        assert_eq!(
            toggled("bookmark", "bookmark.fill", false),
            ("bookmark", Tint::Secondary)
        );
    }
}
