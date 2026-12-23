//! Closing documents, tabs and windows: what a close would lose, what a window does once a document left one of its
//! tabs, and which layout of a closing window counts.

use std::cell::Cell;

use splat_i18n::{t, tf};

use crate::flag::Raised;

/// What a window does once a document left one of its tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// The workspace stays open with the welcome page in the tab.
    Welcome,
    CloseTab,
    /// The tab in front shows its other documents.
    ShowRest,
    Nothing,
}

/// The tab a document left: whether it is empty now, the window's only one and in front, and whether the workspace
/// stays open without its last document.
pub struct Left {
    pub empty: bool,
    pub last: bool,
    pub front: bool,
    pub keeps: bool,
}

impl Left {
    #[must_use]
    pub fn then(&self) -> Then {
        match self {
            Left {
                empty: true,
                last: true,
                keeps: true,
                ..
            } => Then::Welcome,
            Left { empty: true, .. } => Then::CloseTab,
            Left { front: true, .. } => Then::ShowRest,
            _ => Then::Nothing,
        }
    }
}

/// How far a window is in closing.
#[derive(Default)]
pub struct Closing {
    /// Whether the window closed; it stays among the open ones until the main queue gets to it, but has nothing left
    /// to write down.
    closed: Cell<bool>,
    /// Whether several of the window's tabs close at once, whose layout was kept before the first went.
    tabs_close: Cell<bool>,
}

impl Closing {
    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    /// The window closed.
    pub fn close(&self) {
        self.closed.set(true);
    }

    /// Whether the layout is still the one to keep: not once the first of several tabs went.
    pub fn keeps_layout(&self) -> bool {
        !self.tabs_close.get()
    }

    /// Counts the tabs as closing at once until the guard drops.
    pub fn tabs_close(&self) -> Raised<'_> {
        Raised::raise(&self.tabs_close)
    }

    /// Says whether the tabs close at once, for a close whose end no guard marks.
    pub fn set_tabs_close(&self, close: bool) {
        self.tabs_close.set(close);
    }
}

/// What replacing a window's folder would lose.
#[derive(Default)]
pub struct Losses {
    /// The documents with unsaved changes.
    pub unsaved: Vec<String>,
    /// The agents and programs that run.
    pub running: Vec<String>,
}

impl Losses {
    pub fn is_empty(&self) -> bool {
        self.unsaved.is_empty() && self.running.is_empty()
    }

    /// Adds what closing `other` too would lose.
    pub fn add(&mut self, other: Losses) {
        self.unsaved.extend(other.unsaved);
        self.running.extend(other.running);
    }

    /// What the sheet says is at stake, a line each.
    pub fn detail(&self) -> String {
        let mut lines = Vec::new();
        if !self.unsaved.is_empty() {
            lines.push(tf("Ungesicherte Änderungen: {}", &[&self.unsaved.join(", ")]));
        }
        if !self.running.is_empty() {
            lines.push(tf("Läuft noch: {}", &[&self.running.join(", ")]));
        }
        lines.push(t("„Alles schließen“ verwirft die Änderungen und beendet, was noch läuft.").to_string());
        lines.join("\n")
    }
}

/// How a window takes up another folder in place of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replaces {
    /// A sheet on the window waits for its answer, which replacing would give for the user, so the folder gets a window
    /// of its own.
    Beside,
    AtOnce,
    /// The user is asked, as something would be lost.
    Asks,
}

/// How a window that shows a sheet while `asking` and would lose `losses` takes up another folder.
#[must_use]
pub fn replaces(asking: bool, losses: impl FnOnce() -> bool) -> Replaces {
    if asking {
        Replaces::Beside
    } else if losses() {
        Replaces::Asks
    } else {
        Replaces::AtOnce
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY_LAST: Left = Left {
        empty: true,
        last: true,
        front: true,
        keeps: true,
    };

    #[test]
    fn a_workspace_that_stays_shows_the_welcome_page_in_its_last_tab() {
        assert_eq!(EMPTY_LAST.then(), Then::Welcome);
    }

    #[test]
    fn an_empty_tab_closes_beside_others_or_with_its_window() {
        assert_eq!(
            Left {
                last: false,
                ..EMPTY_LAST
            }
            .then(),
            Then::CloseTab
        );
        assert_eq!(
            Left {
                keeps: false,
                ..EMPTY_LAST
            }
            .then(),
            Then::CloseTab
        );
    }

    #[test]
    fn only_the_tab_in_front_shows_what_is_left_in_it() {
        let rest = Left {
            empty: false,
            ..EMPTY_LAST
        };
        assert_eq!(rest.then(), Then::ShowRest);
        assert_eq!(Left { front: false, ..rest }.then(), Then::Nothing);
    }

    #[test]
    fn the_layout_stays_as_it_was_before_the_first_of_several_tabs_closed() {
        let state = Closing::default();
        assert!(state.keeps_layout() && !state.is_closed());
        {
            let _outer = state.tabs_close();
            drop(state.tabs_close());
            assert!(!state.keeps_layout());
        }
        assert!(state.keeps_layout());
        state.close();
        assert!(state.is_closed());
    }

    #[test]
    fn what_is_lost_adds_up_and_is_named_by_what_it_is() {
        let mut losses = Losses::default();
        assert!(losses.is_empty());
        losses.add(Losses {
            unsaved: vec!["a.rs".into()],
            running: Vec::new(),
        });
        losses.add(Losses {
            unsaved: vec!["b.rs".into()],
            running: vec!["cargo".into()],
        });
        assert!(!losses.is_empty());
        let detail = losses.detail();
        let lines: Vec<&str> = detail.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("a.rs, b.rs"), "{detail}");
        assert!(lines[1].contains("cargo"), "{detail}");
    }

    #[test]
    fn a_folder_replaces_another_at_once_only_when_nothing_is_asked_or_lost() {
        assert_eq!(replaces(true, || true), Replaces::Beside);
        assert_eq!(replaces(false, || true), Replaces::Asks);
        assert_eq!(replaces(false, || false), Replaces::AtOnce);
    }
}
