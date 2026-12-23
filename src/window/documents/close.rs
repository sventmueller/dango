//! Closing a window's documents, each once it agrees, and the window tabs that go with their last one.

use std::rc::Rc;

use super::{Tabs, documents_came_forward};
use crate::editor::{Again, Answer};
use crate::window::tabs::TabWindow;
use crate::window::{TabId, WindowController};

/// What closes once the documents of a close agreed after a save they asked for.
pub(in crate::window) type Close = Rc<dyn Fn(&WindowController)>;

pub(super) fn no_again() -> Again {
    Rc::new(|_| {})
}

/// What a window does once a document left one of its tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// The workspace stays open with the welcome page in the tab.
    Welcome,
    CloseTab,
    /// The tab in front shows its other documents.
    ShowRest,
    Nothing,
}

/// The tab a document left: whether it is empty now, the window's only one and in front, and whether the workspace
/// stays open without its last document.
struct Left {
    empty: bool,
    last: bool,
    front: bool,
    keeps: bool,
}

impl Left {
    fn then(&self) -> Then {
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

impl Tabs<'_> {
    /// Closes the document `id` once it agrees, such as an editor with unsaved changes or a pop-up whose page closed
    /// itself; a window tab left without documents closes with it.
    pub(crate) fn close(&self, id: TabId) {
        let (cx, window) = (Rc::clone(self.controller.context()), self.controller.id());
        let again: Again = Rc::new(move |written| {
            if let Some(controller) = cx.windows().get(window.get())
                && written
            {
                controller.tabs().close(id);
            }
        });
        match crate::editor::may_close(self.controller, id, &again) {
            Answer::Yes => self.close_now(id),
            Answer::No => crate::diag::report("closing a tab", format!("the close of document {id:?} was refused")),
            Answer::Later => {}
        }
    }

    /// Closes the document `id` without asking; its window tab goes with it when it was the tab's only one, and the
    /// window with its last tab.
    pub(crate) fn close_now(&self, id: TabId) {
        let Some(tab) = self.holding(id) else { return };
        if !crate::server_tabs::keep_before(self.controller, [(self.controller, id)], move |controller| {
            controller.tabs().close_now(id);
        }) {
            return;
        }
        let split = tab.panes.is_split();
        self.forget(&tab, id);
        if split && !tab.panes.is_split() && self.state.open.is_front(&tab) {
            self.settle_split();
        }
        let left = Left {
            empty: tab.is_empty(),
            last: self.is_last(),
            front: self.state.open.is_front(&tab),
            keeps: self.controller.workspace().keeps(),
        };
        match left.then() {
            Then::Welcome => self.controller.workspace().welcome_in(&tab),
            Then::CloseTab => {
                // A closing window has left its tab group already when AppKit tells its delegate.
                let next = self.neighbour(&tab);
                self.controller.workspace().loosen();
                tab.window().close();
                if let Some(next) = next.filter(|next| self.state.open.holds(next)) {
                    self.bring_forward(&next);
                }
            }
            Then::ShowRest => {
                self.controller.restoring().load_editors_of(&tab);
                documents_came_forward(self.controller);
            }
            Then::Nothing => {}
        }
        crate::session::changed();
    }

    /// Takes the document `id` out of `tab` and tells what showed it that it closes.
    pub(super) fn forget(&self, tab: &TabWindow, id: TabId) {
        let controller = self.controller;
        controller.restoring().forget_editor(id);
        crate::editor::closing(controller, id);
        crate::preview::closing(controller, id);
        crate::debug::closing(controller, id);
        crate::server_tabs::closing(controller, id);
        crate::terminal::closing(controller, id);
        tab.remove(id);
    }

    /// Closes every document without asking, for a window that is about to get the documents of the last run or of
    /// another folder; the window keeps the tab in front, empty, and closes the others.
    pub(crate) fn clear(&self) {
        self.controller.restoring().cancel();
        let tabs = self.all();
        let keep = self.current().or_else(|| tabs.first().cloned());
        for tab in &tabs {
            for document in tab.documents() {
                self.forget(tab, document.id);
            }
        }
        self.controller.workspace().loosen();
        for tab in tabs {
            if keep.as_ref().is_some_and(|keep| !Rc::ptr_eq(keep, &tab)) {
                tab.window().close();
            }
        }
    }

    /// Whether the documents `ids` may close now: no editor holds unsaved changes the user wants to keep. When one
    /// refuses, the tab stays, and editors whose text the user already gave up keep it after all, with their copies
    /// back; when one saves first, they are asked again once it is written, and `close` runs if they all agree.
    pub(in crate::window) fn may_close(&self, ids: &[TabId], close: Close) -> bool {
        let again = self.close_again(ids.to_vec(), close);
        for &id in ids {
            match crate::editor::may_close(self.controller, id, &again) {
                Answer::Yes => {}
                Answer::No => {
                    crate::editor::store_copies(self.controller);
                    return false;
                }
                Answer::Later => return false,
            }
        }
        true
    }

    /// Closes the documents `ids` without asking further once all of them agree.
    pub(in crate::window) fn close_together(&self, ids: &[TabId], close: impl Fn(&WindowController) + 'static) {
        let close: Close = Rc::new(close);
        if self.may_close(ids, Rc::clone(&close)) {
            close(self.controller);
        }
    }

    /// What a close of the documents `ids` that waits for a save does once the file is written.
    fn close_again(&self, ids: Vec<TabId>, close: Close) -> Again {
        let (cx, window) = (Rc::clone(self.controller.context()), self.controller.id());
        Rc::new(move |written| {
            let Some(controller) = cx.windows().get(window.get()) else {
                return;
            };
            if !written {
                crate::editor::store_copies(&controller);
                return;
            }
            let tabs = controller.tabs();
            let open: Vec<TabId> = ids.iter().copied().filter(|id| tabs.holds(*id)).collect();
            if tabs.may_close(&open, Rc::clone(&close)) {
                close(&controller);
            }
        })
    }

    /// A window tab closes: its documents go with it; the window goes with its last tab.
    pub(in crate::window) fn window_tab_closes(&self, tab: &Rc<TabWindow>) {
        if self.state.open.count() == 1 && self.controller.workspace().keeps() {
            self.controller.workspace().welcome_in_place_of(tab);
        }
        if self.state.open.count() == 1 {
            self.controller.window_closes();
        } else {
            crate::window::closing::keep_layout_before(self.controller);
        }
        for document in tab.documents() {
            self.forget(tab, document.id);
        }
        if let Some(next) = self.state.open.remove(tab, self.neighbour(tab)) {
            if self.controller.restoring().is_restoring() {
                self.bring_forward(&next);
            } else {
                self.make_current(&next);
                self.controller.later(|controller| controller.tabs().follow_selection());
            }
        }
        self.retitle(None);
        crate::session::changed();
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
}
