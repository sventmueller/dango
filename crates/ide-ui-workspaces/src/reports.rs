//! What a window makes of what its sessions and hosted tabs report: whether a notification stays away, as OSC 99 `o`
//! asks, and whether a turn that ended asks for attention while its tab is in front anyway.

use ide_terminal::event::Occasion;
use ide_ui_common::workspace_host::AgentStatus;

/// How a session's tab stands as one of its reports arrives.
#[derive(Debug, Clone, Copy, Default)]
pub struct Seen {
    /// Its tab is the window's tab in front.
    pub selected: bool,
    /// The window in front has the keyboard.
    pub key: bool,
    /// The app is active.
    pub app_active: bool,
    /// The app is hidden.
    pub app_hidden: bool,
    /// The window in front is on screen, not in the Dock.
    pub on_screen: bool,
    /// The session has the keyboard of its tab, or no session has.
    pub focused: bool,
}

/// Whether a notification that shows on `occasion` stays away: never for `Always`; while the session has the keyboard
/// for `Unfocused`, as OSC 9 and 777 always did, there per tab; while its tab shows on screen for `Invisible`.
pub fn notice_unwanted(occasion: Occasion, seen: &Seen) -> bool {
    match occasion {
        Occasion::Always => false,
        Occasion::Unfocused => seen.selected && seen.app_active && seen.key && seen.focused,
        Occasion::Invisible => seen.selected && !seen.app_hidden && seen.on_screen,
    }
}

/// The status a hosted tab shows for `status`: a turn that ended needs no attention while the tab is `in_front`.
pub fn hosted_status(status: AgentStatus, in_front: bool) -> AgentStatus {
    match status {
        AgentStatus::Attention if in_front => AgentStatus::Idle,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working() -> Seen {
        Seen {
            selected: true,
            key: true,
            app_active: true,
            app_hidden: false,
            on_screen: true,
            focused: true,
        }
    }

    #[test]
    fn a_notification_stays_away_only_while_the_user_sees_where_it_comes_from() {
        assert!(!notice_unwanted(Occasion::Always, &working()));
        assert!(notice_unwanted(Occasion::Unfocused, &working()));
        assert!(notice_unwanted(Occasion::Invisible, &working()));
        let other_pane = Seen {
            focused: false,
            ..working()
        };
        assert!(
            !notice_unwanted(Occasion::Unfocused, &other_pane),
            "another pane has the keyboard"
        );
        assert!(notice_unwanted(Occasion::Invisible, &other_pane), "but the tab shows");
        let behind = Seen {
            app_active: false,
            key: false,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Unfocused, &behind));
        assert!(
            notice_unwanted(Occasion::Invisible, &behind),
            "on screen behind another app"
        );
        let hidden = Seen {
            app_hidden: true,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Invisible, &hidden));
        let docked = Seen {
            on_screen: false,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Invisible, &docked));
        let other_tab = Seen {
            selected: false,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Unfocused, &other_tab));
        assert!(!notice_unwanted(Occasion::Invisible, &other_tab));
    }

    #[test]
    fn a_tab_in_front_needs_no_attention() {
        assert_eq!(hosted_status(AgentStatus::Attention, true), AgentStatus::Idle);
        assert_eq!(hosted_status(AgentStatus::Attention, false), AgentStatus::Attention);
        assert_eq!(hosted_status(AgentStatus::Waiting, true), AgentStatus::Waiting);
    }

    #[test]
    fn a_notification_for_an_unfocused_session_needs_the_app_and_window_too() {
        let inactive = Seen {
            app_active: false,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Unfocused, &inactive));
        let not_key = Seen {
            key: false,
            ..working()
        };
        assert!(!notice_unwanted(Occasion::Unfocused, &not_key));
        assert!(!notice_unwanted(Occasion::Unfocused, &Seen::default()));
        assert!(!notice_unwanted(Occasion::Invisible, &Seen::default()));
    }

    #[test]
    fn statuses_other_than_attention_pass_unchanged() {
        for in_front in [true, false] {
            assert_eq!(hosted_status(AgentStatus::Idle, in_front), AgentStatus::Idle);
        }
        assert_eq!(hosted_status(AgentStatus::Waiting, false), AgentStatus::Waiting);
    }
}
