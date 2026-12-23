//! The console tabs of the window, oldest first: which one belongs to a session, a tab or a field. A console without a session is either finished or waits for the session being started.

use std::cell::RefCell;
use std::rc::Rc;

use ide_dap::persisted::ConsoleLine;
use ide_ui_common::workspace_host::{TabId, Tabs, Workspace};
use objc2_app_kit::NSTextField;

use super::console::{ConsoleTab, FieldOwner};

/// The window's consoles.
#[derive(Default)]
pub(crate) struct Consoles(RefCell<Vec<Rc<ConsoleTab>>>);

impl Consoles {
    fn find(&self, wanted: impl Fn(&ConsoleTab) -> bool) -> Option<Rc<ConsoleTab>> {
        self.0.borrow().iter().find(|console| wanted(console)).cloned()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    pub(crate) fn all(&self) -> Vec<Rc<ConsoleTab>> {
        self.0.borrow().clone()
    }

    pub(crate) fn newest(&self) -> Option<Rc<ConsoleTab>> {
        self.0.borrow().last().cloned()
    }

    pub(crate) fn of_tab(&self, tab: TabId) -> Option<Rc<ConsoleTab>> {
        self.find(|console| console.tab == Some(tab))
    }

    pub(crate) fn of_session(&self, session: u64) -> Option<Rc<ConsoleTab>> {
        self.find(|console| console.session.get() == Some(session))
    }

    /// The console whose field is `field`.
    pub(crate) fn of_field(&self, field: &NSTextField) -> Option<Rc<ConsoleTab>> {
        TabId::from_tag(field.tag())
            .and_then(|tab| self.of_tab(tab))
            .filter(|console| std::ptr::eq(console.input(), field))
    }

    /// The newest console that waits for the session being started.
    pub(crate) fn waiting(&self) -> Option<Rc<ConsoleTab>> {
        let consoles = self.0.borrow();
        let mut newest_first = consoles.iter().rev();
        newest_first
            .find(|console| !console.is_finished() && console.session.get().is_none())
            .cloned()
    }

    /// The console a new session called `name` writes to: a finished one is used again, else a new tab opens behind
    /// the one in front.
    pub(crate) fn for_start(&self, owner: &FieldOwner, window: &Workspace, name: &str) -> Rc<ConsoleTab> {
        if let Some(console) = self.find(|console| console.is_finished() && console.session.get().is_none()) {
            console.start_over(window, name);
            return console;
        }
        let front = window.selected_tab();
        let console = ConsoleTab::open(owner, window, 0, name);
        console.session.set(None);
        if let Some(front) = front {
            window.select_tab_by_id(front);
        }
        self.0.borrow_mut().push(console.clone());
        console
    }

    /// Opens the finished console `title` with `history`, as the layout brings it back.
    pub(crate) fn reopen(&self, owner: &FieldOwner, window: &Workspace, title: &str, history: Vec<ConsoleLine>) {
        let console = ConsoleTab::reopen(owner, window, title, history);
        self.0.borrow_mut().push(console);
    }

    /// The tab of a console closed.
    pub(crate) fn closed(&self, tab: TabId) {
        self.0.borrow_mut().retain(|console| console.tab != Some(tab));
    }
}
