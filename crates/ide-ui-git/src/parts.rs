//! What each part of a Git panel keeps: the list, the commit message and the model that writes one, the history, the
//! stash and the remote. What the parts do with their panel is in the module of each.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ide_git::CommitId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn};
use objc2_foundation::{NSDateFormatter, NSUndoManager};

#[cfg(feature = "messages")]
use super::draft::Draft;
use super::model::{RowKey, Task};
use super::ui::Ui;
use ide_ui_common::panel::KeyedTree;
use ide_ui_common::util::ns;

/// The Git list as its outline view sees it: an object and a cell for each row, and the rows below each one.
#[derive(Default)]
pub(crate) struct List {
    pub(crate) tree: KeyedTree<RowKey>,
    /// Writes the times of commits in their tooltips.
    pub(crate) dates: OnceCell<Retained<NSDateFormatter>>,
    /// The keys below each row the outline asked for, kept until the state changes.
    pub(crate) children: RefCell<HashMap<Option<RowKey>, Rc<[RowKey]>>>,
    /// The state changed while the page was out of view, so the list reloads when it comes into view.
    pub(crate) stale: Cell<bool>,
    /// The rows the open context menu acts on.
    pub(crate) menu_keys: RefCell<Vec<RowKey>>,
}

impl List {
    pub(crate) fn tree(&self) -> &KeyedTree<RowKey> {
        &self.tree
    }

    /// The rows below `parent`, the sections for the top; `read` reads them from the state when they are not kept.
    pub(crate) fn children(
        &self,
        parent: Option<&RowKey>,
        read: impl FnOnce(Option<&RowKey>) -> Vec<RowKey>,
    ) -> Rc<[RowKey]> {
        let parent = parent.cloned();
        if let Some(found) = self.children.borrow().get(&parent) {
            return found.clone();
        }
        let found: Rc<[RowKey]> = read(parent.as_ref()).into();
        self.children.borrow_mut().insert(parent, found.clone());
        found
    }

    /// Forgets the rows below each row, as the state is about to change.
    pub(crate) fn invalidate(&self) {
        self.children.borrow_mut().clear();
    }

    /// The formatter of the day and time in the user's format.
    pub(crate) fn dates(&self) -> &NSDateFormatter {
        self.dates.get_or_init(dates)
    }

    /// Lets go of the rows' objects and cells along with the views.
    pub(crate) fn release(&self) {
        self.tree.keep(|_| false);
        self.children.borrow_mut().clear();
        self.stale.set(false);
    }

    pub(crate) fn menu_keys(&self) -> Vec<RowKey> {
        self.menu_keys.borrow().clone()
    }

    pub(crate) fn set_menu_keys(&self, keys: Vec<RowKey>) {
        *self.menu_keys.borrow_mut() = keys;
    }
}

/// A formatter of the day and time in the user's format.
pub(crate) fn dates() -> Retained<NSDateFormatter> {
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(objc2_foundation::NSDateFormatterStyle::LongStyle);
    formatter.setTimeStyle(objc2_foundation::NSDateFormatterStyle::ShortStyle);
    formatter
}

/// The commit message and what follows committing it.
pub(crate) struct Composer {
    /// The commit message's own undo, apart from the window's, so its steps stay with the message.
    pub(crate) undo: Retained<NSUndoManager>,
    /// The commit message and whether it amends, kept while the views are let go.
    pub(crate) kept: RefCell<(String, bool)>,
    /// What follows the commit that runs: a push, or a pull and then a push.
    pub(crate) after: Cell<Option<Task>>,
}

impl Composer {
    pub(crate) fn new(mtm: MainThreadMarker) -> Composer {
        Composer {
            undo: NSUndoManager::new(mtm),
            kept: RefCell::new((String::new(), false)),
            after: Cell::new(None),
        }
    }

    /// The undo of the message's text view.
    pub(crate) fn undo(&self) -> Retained<NSUndoManager> {
        self.undo.clone()
    }

    /// Puts the message kept while the views were let go into the views built anew.
    pub(crate) fn restore(&self, ui: &Ui) {
        let (message, amend) = self.kept.take();
        ui.message.setString(&ns(&message));
        ui.amend.setState(if amend {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }

    /// Keeps the message of the views that go.
    pub(crate) fn keep(&self, ui: &Ui) {
        let amend = ui.amend.state() == NSControlStateValueOn;
        *self.kept.borrow_mut() = (ui.message.string().to_string(), amend);
        // Its steps would act on the text view that goes.
        self.undo.removeAllActions();
    }

    /// Switches amending off after the commit of `message` and empties the commit message, unless the user wrote
    /// another one meanwhile.
    pub(crate) fn clear(&self, ui: Option<&Ui>, message: &str) {
        match ui {
            Some(ui) => {
                if ui.message_text() == message {
                    ui.message.setString(&ns(""));
                }
                ui.amend.setState(NSControlStateValueOff);
                ui.show_placeholder();
            }
            None => {
                let mut kept = self.kept.borrow_mut();
                if kept.0 == message {
                    kept.0.clear();
                }
                kept.1 = false;
            }
        }
    }

    /// Replaces the message kept while the views are let go.
    #[cfg(feature = "messages")]
    pub(crate) fn keep_text(&self, text: &str) {
        self.kept.borrow_mut().0 = text.to_string();
    }

    /// Nothing follows the commit, which does not happen.
    #[cfg(feature = "secrets")]
    pub(crate) fn forget_after(&self) {
        self.after.set(None);
    }
}

/// The panel's history beyond its rows: what commits changed, read once one opens or the pointer rests on it, the
/// next page of the graph, and what the menu of a commit or of a file below one does.
#[derive(Default)]
pub(crate) struct History {
    pub(crate) reading: RefCell<HashSet<CommitId>>,
}

/// The panel's stash: what its entries changed, read once one opens or the pointer rests on it; parking changes, and
/// applying, removing and deleting entries, each after saving the open documents; finishing or abandoning an apply
/// that met conflicts.
#[derive(Default)]
pub(crate) struct Stashes {
    pub(crate) reading: RefCell<HashSet<CommitId>>,
}

/// What a fetch, pull or push that runs still has to know.
#[derive(Default)]
pub(crate) struct Remote {
    /// Whether a push follows the pull that runs.
    pub(crate) push_after_pull: Cell<bool>,
    /// Whether the next task may use this Mac's ssh agent on the server, as the user chose for it alone.
    pub(crate) forward_agent: Cell<bool>,
}

/// Has a model write the commit message of a Git panel.
#[cfg(feature = "messages")]
#[derive(Default)]
pub(crate) struct Writer {
    pub(crate) draft: RefCell<Draft>,
}
