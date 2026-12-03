//! What a close asks and ends: the pane or the tab ⌘W takes, what closing a window does, whether the user is
//! asked before running programs end, what closing a workspace's last tab does and which workspace takes the place of
//! one left without tabs.

use crate::policy::{LastTab, Policy};

/// What ⌘W closes in the tab in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    /// The active pane, by its session, as other panes stay.
    Pane(u64),
    /// The whole tab.
    Tab,
}

/// What ⌘W closes of a tab with `panes` panes whose active session is `focused`.
pub fn active(panes: usize, focused: Option<u64>) -> Active {
    match focused {
        Some(view) if panes > 1 => Active::Pane(view),
        _ => Active::Tab,
    }
}

/// What closing a window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// The quick terminal closes with all it shows once the user agreed.
    Quick,
    /// The app's last window quits the app, which keeps every workspace, tab and session for the next start.
    Quit,
    /// The window closes with all it shows once its editors and the user agreed.
    Close,
}

/// What closing a window does under `policy` while workspaces are `enabled`: the quick terminal's, or one while
/// `others_shown`, another of the app's windows shows.
pub fn window(policy: &Policy, enabled: bool, quick: bool, others_shown: bool) -> Window {
    if quick {
        Window::Quick
    } else if others_shown || !(policy.last_window_quits && policy.enabled(enabled)) {
        Window::Close
    } else {
        Window::Quit
    }
}

/// Whether a click on a window's close button closes all its workspaces after one question instead of its tab in
/// front: while the workspace that shows, unless it is `away` itself, has `others` beside it, or when it `quits` the
/// app.
pub fn closes_whole_window(away: bool, others: usize, quits: bool) -> bool {
    (!away && others > 0) || quits
}

/// What closing a workspace's last tab does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastTabClosed {
    /// The workspace gives its place to the first one with tabs.
    GiveWay,
    /// The workspace stays with a page of its own in the tab's place.
    Welcome,
    /// Its window closes, as workspaces are off or the window closes anyway.
    CloseWindow,
}

/// What closing a workspace's last tab does under `policy` while workspaces are `enabled`, and while its window
/// `closing` already, by its close button, a removal or the app quitting.
pub fn last_tab(policy: &Policy, enabled: bool, closing: bool) -> LastTabClosed {
    if closing || !policy.enabled(enabled) {
        return LastTabClosed::CloseWindow;
    }
    match policy.last_tab {
        LastTab::GivesWay => LastTabClosed::GiveWay,
        LastTab::Stays => LastTabClosed::Welcome,
    }
}

/// Whether the user is asked before the programs `busy` end, as the settings ask for that while one runs.
pub fn asks(busy: &[String], confirm_close: bool) -> bool {
    confirm_close && !busy.is_empty()
}

/// The workspace that comes to the front in place of one left without tabs: the first of `workspaces`, each by its id
/// and number of tabs in the sidebar's order, that has tabs; so a pinned one first.
pub fn next_with_tabs(workspaces: impl IntoIterator<Item = (u64, usize)>) -> Option<u64> {
    workspaces.into_iter().find(|(_, tabs)| *tabs > 0).map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_w_takes_the_active_pane_while_others_stay_and_else_the_tab() {
        assert_eq!(active(3, Some(7)), Active::Pane(7));
        assert_eq!(active(1, Some(7)), Active::Tab, "the last pane takes its tab");
        assert_eq!(active(1, None), Active::Tab, "a tab without panes, such as an agent's");
        assert_eq!(active(2, None), Active::Tab);
    }

    const PINNED: Policy = Policy {
        pinned_first: true,
        last_tab: LastTab::GivesWay,
        last_window_quits: true,
        switchable: false,
        trust: crate::policy::Trust::PerWorkspace,
    };

    const SWITCHABLE: Policy = Policy {
        pinned_first: false,
        last_tab: LastTab::Stays,
        last_window_quits: true,
        switchable: true,
        trust: crate::policy::Trust::PerFolder,
    };

    #[test]
    fn the_last_window_quits_and_any_other_closes() {
        assert_eq!(
            window(&PINNED, false, false, false),
            Window::Quit,
            "not switchable, so always on"
        );
        assert_eq!(window(&PINNED, true, false, true), Window::Close);
        assert_eq!(
            window(&PINNED, true, true, false),
            Window::Quick,
            "the quick terminal never quits the app"
        );
        assert_eq!(window(&PINNED, true, true, true), Window::Quick);
        assert_eq!(window(&SWITCHABLE, true, false, false), Window::Quit);
        assert_eq!(
            window(&SWITCHABLE, false, false, false),
            Window::Close,
            "with workspaces off the last window closes as before"
        );
        let staying = Policy {
            last_window_quits: false,
            ..PINNED
        };
        assert_eq!(window(&staying, true, false, false), Window::Close);
    }

    #[test]
    fn the_close_button_closes_every_workspace_of_the_window_that_has_others_or_quits() {
        assert!(closes_whole_window(false, 2, false));
        assert!(
            !closes_whole_window(false, 0, false),
            "a window of one workspace closes its tab"
        );
        assert!(!closes_whole_window(true, 2, false), "a workspace off screen");
        assert!(closes_whole_window(false, 0, true));
    }

    #[test]
    fn the_last_tab_gives_way_or_leaves_a_page_of_its_own() {
        assert_eq!(last_tab(&PINNED, true, false), LastTabClosed::GiveWay);
        assert_eq!(last_tab(&SWITCHABLE, true, false), LastTabClosed::Welcome);
        assert_eq!(
            last_tab(&SWITCHABLE, false, false),
            LastTabClosed::CloseWindow,
            "workspaces off"
        );
        assert_eq!(
            last_tab(&SWITCHABLE, true, true),
            LastTabClosed::CloseWindow,
            "the window closes anyway"
        );
    }

    #[test]
    fn the_user_is_asked_only_while_a_program_runs_and_the_settings_ask() {
        let busy = vec!["vim".to_string()];
        assert!(asks(&busy, true));
        assert!(!asks(&busy, false));
        assert!(!asks(&[], true));
    }

    #[test]
    fn a_workspace_without_tabs_gives_way_to_the_first_with_tabs() {
        assert_eq!(
            next_with_tabs([(1, 2), (5, 0), (9, 1)]),
            Some(1),
            "the Terminal comes first"
        );
        assert_eq!(next_with_tabs([(1, 0), (5, 0), (9, 1)]), Some(9));
        assert_eq!(
            next_with_tabs([(1, 0), (5, 0)]),
            None,
            "with the last tab of all nothing shows"
        );
    }
}
