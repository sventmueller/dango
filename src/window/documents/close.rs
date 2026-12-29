//! Closing a window's documents, each once it agrees, and the window tabs that go with their last one.

use std::rc::Rc;

use ide_window_model::closing::{Left, Then};

use super::{Tabs, documents_came_forward};
use crate::editor::{Again, Answer};
use crate::window::flow::all_agree;
use crate::window::tabs::TabWindow;
use crate::window::{TabId, WindowController};

/// What closes once the documents of a close agreed after a save they asked for.
pub(in crate::window) type Close = Rc<dyn Fn(&WindowController)>;

/// Who closes a document; only what the user closes is kept to open again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    User,
    Other,
}

pub(super) fn no_again() -> Again {
    Rc::new(|_| {})
}

impl Tabs<'_> {
    /// Closes the document `id` for the user once it agrees, such as an editor with unsaved changes; a window tab left
    /// without documents closes with it.
    pub(crate) fn close(&self, id: TabId) {
        self.close_by(id, By::User);
    }

    /// `close` for a document that closes by itself, such as a pop-up whose page did.
    pub(crate) fn close_unasked(&self, id: TabId) {
        self.close_by(id, By::Other);
    }

    fn close_by(&self, id: TabId, by: By) {
        if self.controller.workspace().holds_fixed(id) {
            return;
        }
        let (cx, window) = (Rc::clone(self.controller.context()), self.controller.id());
        let again: Again = Rc::new(move |written| {
            if let Some(controller) = cx.windows().get(window.get())
                && written
            {
                controller.tabs().close_by(id, by);
            }
        });
        match self.editor_may_close(id, &again) {
            Answer::Yes => self.close_now_by(id, by),
            Answer::No => crate::diag::report("closing a tab", format!("the close of document {id:?} was refused")),
            Answer::Later => {}
        }
    }

    /// Closes the document `id` for the user without asking; its window tab goes with it when it was the tab's only
    /// one, and the window with its last tab.
    pub(crate) fn close_now(&self, id: TabId) {
        self.close_now_by(id, By::User);
    }

    /// `close_now` for a document the server's list no longer has, as it closed on another device.
    pub(crate) fn close_elsewhere(&self, id: TabId) {
        self.close_now_by(id, By::Other);
    }

    fn close_now_by(&self, id: TabId, by: By) {
        let Some(tab) = self
            .holding(id)
            .filter(|_| !self.controller.workspace().holds_fixed(id))
        else {
            return;
        };
        if !self.controller.context().beyond().server_tabs.may_go(
            self.controller,
            &[(self.controller, id)],
            Box::new(move |controller| controller.tabs().close_now_by(id, by)),
        ) {
            return;
        }
        if by == By::User {
            self.keep_closed(&[id]);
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
        crate::window::record::changed();
    }

    /// Takes the document `id` out of `tab` and tells what showed it that it closes.
    pub(super) fn forget(&self, tab: &TabWindow, id: TabId) {
        let controller = self.controller;
        controller.restoring().forget_editor(id);
        crate::editor::closing(controller.context().editor(), controller, id);
        ide_ui_preview::tab_closing(controller.context().previews(), controller.handle().id(), id);
        controller.context().beyond().documents.closing(controller, id);
        if let Some(document) = tab.panes.document(id) {
            // A document moved between tabs has steps in each it was edited in.
            for tab in self.all() {
                ide_ui_common::util::forget_undo(&tab.undo_manager(), &document.host);
            }
        }
        tab.remove(id);
        controller.context().calls().closed(&(controller.id(), id));
    }

    /// Closes every document without asking, for a window that is about to get the documents of the last run or of
    /// another folder; the window keeps the tab in front, empty, and closes the others.
    pub(crate) fn clear(&self) {
        self.controller.restoring().cancel();
        self.forget_closed();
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

    /// Whether the editor in the document `id`, if it is one, may close now; for `Later`, `again` hears of its save.
    pub(super) fn editor_may_close(&self, id: TabId, again: &Again) -> Answer {
        crate::editor::may_close(self.controller.context().editor(), self.controller, id, again)
    }

    /// Whether the documents `ids` may close now: no editor holds unsaved changes the user wants to keep. When one
    /// refuses, the tab stays, and editors whose text the user already gave up keep it after all, with their copies
    /// back; when one saves first, they are asked again once it is written, and `close` runs if they all agree.
    pub(in crate::window) fn may_close(&self, ids: &[TabId], close: Close) -> bool {
        let again = self.close_again(ids.to_vec(), close);
        let answer = all_agree(ids.iter(), |id| self.editor_may_close(*id, &again));
        if answer == Answer::No {
            self.controller.workspace().keep_texts();
        }
        answer == Answer::Yes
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
                controller.workspace().keep_texts();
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
        crate::window::record::changed();
    }
}
