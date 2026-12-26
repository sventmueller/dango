//! What the user does with the panes of a window tab: splitting, closing a pane, filling the tab with one pane,
//! moving through a pane's documents, and what a pane's tabs do.

use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;

use super::Tabs;
use crate::window::panes::Side;
use crate::window::{TabId, WindowController};

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// What the user does with the panes of a window's tabs, which the tabs themselves hold.
pub(crate) struct Panes<'a> {
    controller: &'a WindowController,
    tabs: Tabs<'a>,
}

impl WindowController {
    pub(crate) fn panes(&self) -> Panes<'_> {
        Panes {
            controller: self,
            tabs: self.tabs(),
        }
    }
}

/// What the menu's pane commands have to work on in the tab in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Room {
    pub(crate) panes: usize,
    pub(crate) documents: usize,
    /// Whether the active pane fills the tab.
    pub(crate) zoomed: bool,
}

impl Room {
    /// Whether the pane command `action` can run; none for another command.
    pub(in crate::window) fn allows(self, action: Sel) -> Option<bool> {
        let answer = match action {
            a if a == sel!(ideFocusNextPanel:) => self.panes > 1,
            a if a == sel!(ideClosePane:) => self.panes > 1 || self.documents > 0,
            a if a == sel!(ideZoomPane:) => self.panes > 1 || self.zoomed,
            a if a == sel!(ideNextPaneTab:) || a == sel!(idePreviousPaneTab:) => self.documents > 1,
            a if a == sel!(ideSplitRight:) || a == sel!(ideSplitBelow:) => self.panes > 0,
            _ => return None,
        };
        Some(answer)
    }
}

impl Panes<'_> {
    /// A click on the tab of the document `id` in a pane's bar; a double click keeps a preview.
    pub(in crate::window) fn tab_clicked(&self, id: TabId, count: isize) {
        if count >= 2 {
            self.tabs.keep(id);
        }
        if let Some(tab) = self.tabs.holding(id) {
            tab.activate(id);
            crate::window::record::changed();
        }
    }

    pub(in crate::window) fn drag_tab(&self, id: TabId, point: NSPoint) {
        if let Some(tab) = self.tabs.holding(id) {
            tab.panes.drag(id, point);
        }
    }

    pub(in crate::window) fn drop_tab(&self, id: TabId, point: NSPoint) {
        let Some(tab) = self.tabs.holding(id) else {
            return;
        };
        if tab.panes.drop(id, point) {
            self.tabs.settle_split();
            if let Some(tab) = self.tabs.holding(id) {
                tab.activate(id);
            }
            crate::window::record::changed();
        }
    }

    pub(in crate::window) fn holds_more(&self, id: TabId) -> bool {
        self.tabs
            .holding(id)
            .is_some_and(|tab| tab.panes.of_document(id).is_some_and(|pane| tab.panes.count(pane) > 1))
    }

    /// Closes the other documents of the pane of `id` once all of them agree.
    pub(in crate::window) fn close_other_tabs(&self, id: TabId) {
        let Some(tab) = self.tabs.holding(id) else {
            return;
        };
        let Some(pane) = tab.panes.of_document(id) else { return };
        let mut others = super::ids_of(&tab.panes.documents_in(pane));
        others.retain(|other| *other != id);
        let closing = others.clone();
        self.tabs.close_together(&others, move |controller| {
            for other in &closing {
                controller.tabs().close_now(*other);
            }
        });
    }

    /// Moves the document `id` into a new pane at `side` of its own, which keeps its other documents.
    pub(in crate::window) fn split_off(&self, id: TabId, side: Side) {
        let Some(tab) = self.tabs.holding(id) else {
            return;
        };
        if tab.panes.split_off(id, side) {
            self.tabs.settle_split();
            tab.activate(id);
            crate::window::record::changed();
        }
    }

    /// Splits the active pane of the tab in front at `side`: its document in front moves into the new pane while it
    /// has others, else the new pane opens empty and active, for the next document.
    pub(in crate::window) fn split_active(&self, side: Side) {
        let Some(tab) = self.tabs.current() else {
            return;
        };
        let Some((new, moved)) = tab.panes.split_active(side) else {
            return;
        };
        self.tabs.settle_split();
        match moved {
            Some(moved) => tab.activate(moved),
            None => tab.activate_pane(new),
        }
        crate::window::record::changed();
    }

    /// Closes the active pane of the tab in front, as `close_by_tag` does.
    pub(in crate::window) fn close_active(&self) {
        self.close_by_tag(None);
    }

    /// Closes the pane numbered `number` in the tab in front, or its active pane: its documents move into the pane
    /// before it, else the one after; a preview's pane and the last pane close with their documents once they all
    /// agree, and an empty pane goes unless it is the last.
    pub(in crate::window) fn close_by_tag(&self, number: Option<isize>) {
        let Some(tab) = self.tabs.current() else {
            return;
        };
        let pane = number
            .and_then(|number| usize::try_from(number).ok())
            .filter(|number| *number > 0)
            .and_then(|number| tab.panes.by_number(number))
            .unwrap_or_else(|| tab.panes.active());
        let documents = tab.panes.documents_in(pane);
        if documents.is_empty() {
            tab.panes.remove_pane(pane);
            self.tabs.settle_split();
            tab.activate_pane(tab.panes.active());
            return;
        }
        if let Some(heir) = tab.panes.close_pane(pane) {
            let front = tab.panes.front(heir).map(|document| document.id);
            self.tabs.settle_split();
            if let Some(front) = front
                && let Some(tab) = self.tabs.holding(front)
            {
                tab.activate(front);
            }
            crate::window::record::changed();
            return;
        }
        let ids = super::ids_of(&documents);
        let closing = ids.clone();
        self.tabs.close_together(&ids, move |controller| {
            for &id in &closing {
                controller.tabs().close_now(id);
            }
        });
    }

    /// Makes the pane numbered `number` the active one and opens the menu of new tabs below its "+" `button`, so what
    /// the user picks opens in that pane.
    pub(in crate::window) fn new_tab_in_pane(&self, number: isize, button: Option<&objc2_app_kit::NSView>) {
        let Some(tab) = self.tabs.current() else {
            return;
        };
        let pane = usize::try_from(number)
            .ok()
            .and_then(|number| tab.panes.by_number(number));
        if let Some(pane) = pane {
            tab.activate_pane(pane);
        }
        match button {
            Some(button) => crate::window::new_tab_button::open_below(self.controller, button),
            None => crate::window::new_tab_button::open(self.controller),
        }
    }

    /// Fills the tab in front with its active pane alone, or shows the other panes again.
    pub(in crate::window) fn toggle_zoom(&self) {
        let Some(tab) = self.tabs.current() else {
            return;
        };
        let pane = tab.panes.active();
        tab.panes.toggle_zoom(pane);
        tab.activate_pane(pane);
    }

    /// Brings the document `step` places from the one in front of the active pane to the front.
    pub(in crate::window) fn select_tab_relative(&self, step: isize) {
        let Some(tab) = self.tabs.current() else {
            return;
        };
        let pane = tab.panes.active();
        tab.panes.select_relative(step);
        if let Some(front) = tab.panes.front(pane) {
            tab.activate(front.id);
        }
    }

    /// What the pane commands have to work on; nothing without a tab.
    pub(in crate::window) fn room(&self) -> Room {
        let Some(tab) = self.tabs.current() else {
            return Room::default();
        };
        Room {
            panes: tab.panes.all().len(),
            documents: tab.panes.count(tab.panes.active()),
            zoomed: tab.panes.is_zoomed(),
        }
    }

    /// The panes of the tab in front, each by its number and the title of its document in front.
    pub(crate) fn choices(&self) -> Vec<(usize, Option<String>)> {
        let Some(tab) = self.tabs.current() else {
            return Vec::new();
        };
        tab.panes
            .all()
            .into_iter()
            .map(|pane| (pane.number(), tab.panes.front(pane).map(|doc| doc.title())))
            .collect()
    }
}

/// The side a split from the toolbar or the menu goes to: below on a click with Option held, else right, as Xcode's
/// "Add Editor" does.
pub(in crate::window) fn side_with_option() -> Side {
    objc2::MainThreadMarker::new()
        .and_then(|mtm| NSApplication::sharedApplication(mtm).currentEvent())
        .map_or(Side::Right, |event| side_for(event.r#type(), event.modifierFlags()))
}

/// The side a split goes to that an event of `kind` with `flags` asked for. A shortcut may contain Option itself, so
/// there it says nothing about the side.
fn side_for(kind: NSEventType, flags: NSEventModifierFlags) -> Side {
    if kind != NSEventType::KeyDown && flags.contains(NSEventModifierFlags::Option) {
        Side::Below
    } else {
        Side::Right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALONE: Room = Room {
        panes: 1,
        documents: 1,
        zoomed: false,
    };

    #[test]
    fn option_splits_below_on_a_click_but_not_as_part_of_a_shortcut() {
        let option = NSEventModifierFlags::Option;
        let shortcut = option | NSEventModifierFlags::Command;
        assert!(side_for(NSEventType::LeftMouseUp, option) == Side::Below);
        assert!(side_for(NSEventType::LeftMouseUp, NSEventModifierFlags::empty()) == Side::Right);
        assert!(side_for(NSEventType::KeyDown, shortcut) == Side::Right);
    }

    #[test]
    fn moving_through_panes_needs_two() {
        assert_eq!(ALONE.allows(sel!(ideFocusNextPanel:)), Some(false));
        assert_eq!(Room { panes: 2, ..ALONE }.allows(sel!(ideFocusNextPanel:)), Some(true));
    }

    #[test]
    fn the_last_pane_closes_only_with_a_document_in_it() {
        assert_eq!(ALONE.allows(sel!(ideClosePane:)), Some(true));
        assert_eq!(Room { documents: 0, ..ALONE }.allows(sel!(ideClosePane:)), Some(false));
    }

    #[test]
    fn a_pane_that_fills_the_tab_can_give_the_others_back() {
        assert_eq!(ALONE.allows(sel!(ideZoomPane:)), Some(false));
        assert_eq!(Room { zoomed: true, ..ALONE }.allows(sel!(ideZoomPane:)), Some(true));
    }

    #[test]
    fn without_a_tab_nothing_splits_and_other_commands_are_not_judged() {
        let none = Room::default();
        assert_eq!(none.allows(sel!(ideSplitRight:)), Some(false));
        assert_eq!(ALONE.allows(sel!(ideSplitBelow:)), Some(true));
        assert_eq!(ALONE.allows(sel!(ideNextPaneTab:)), Some(false));
        assert_eq!(none.allows(sel!(ideNewTab:)), None);
    }
}
