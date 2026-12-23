//! What showing or hiding a workspace's panel does: a panel opening shows the sidebar if it was hidden and brings
//! its workspace forward, and the panel that showed before lets go of what it holds unless it is the one opening.

/// What follows from a panel opening or closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch<P> {
    /// The sidebar shows first, as it was hidden.
    pub show_sidebar: bool,
    /// The panel's workspace comes forward, as another was selected.
    pub bring_forward: bool,
    /// The panel that showed before and goes.
    pub let_go: Option<P>,
}

/// What follows from `panel` opening or closing, `open`, while `before` showed, the sidebar was `sidebar_shown` and the
/// panel's workspace `selected`.
pub fn switch<P: Copy + Eq>(panel: P, open: bool, before: Option<P>, sidebar_shown: bool, selected: bool) -> Switch<P> {
    Switch {
        show_sidebar: open && !sidebar_shown,
        bring_forward: open && !selected,
        let_go: before.filter(|gone| !(open && *gone == panel)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Panel {
        Files,
        Git,
    }

    #[test]
    fn opening_a_panel_shows_it_where_the_user_works_and_lets_the_other_go() {
        let opened = switch(Panel::Git, true, Some(Panel::Files), false, false);
        assert_eq!(
            opened,
            Switch {
                show_sidebar: true,
                bring_forward: true,
                let_go: Some(Panel::Files),
            }
        );
        let again = switch(Panel::Git, true, Some(Panel::Git), true, true);
        assert_eq!(again.let_go, None, "the panel that opens keeps what it holds");
        assert!(!again.show_sidebar && !again.bring_forward);
    }

    #[test]
    fn closing_a_panel_lets_it_go_and_moves_nothing() {
        let closed = switch(Panel::Files, false, Some(Panel::Files), false, false);
        assert_eq!(
            closed,
            Switch {
                show_sidebar: false,
                bring_forward: false,
                let_go: Some(Panel::Files),
            }
        );
        assert_eq!(switch(Panel::Files, false, None, true, true).let_go, None);
    }
}
