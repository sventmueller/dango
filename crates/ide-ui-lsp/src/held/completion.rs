//! The completion list on view and the snippet being filled in.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;

use ide_lsp::Ticket;
use ide_lsp::lsp_types::CompletionItem;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSControlTextEditingDelegate, NSPanel, NSTableView};
use objc2_foundation::NSObjectProtocol;

/// The tab stops of an inserted snippet still to visit, in order; the last is where the cursor ends.
pub(crate) struct Session {
    pub(crate) stops: Vec<Range<usize>>,
}

#[derive(Default)]
pub(crate) struct ListIvars {
    pub(crate) panel: RefCell<Option<Retained<NSPanel>>>,
    pub(crate) table: RefCell<Option<Retained<NSTableView>>>,
    /// The editor it completes in, by its serial.
    pub(crate) view: Cell<Option<EditorSerial>>,
    pub(crate) items: RefCell<Vec<CompletionItem>>,
    /// The slot of the server each item came from, which resolves it (E140).
    pub(crate) origins: RefCell<Vec<u64>>,
    /// The request whose items the list holds; later answers to it are added, not put in place.
    pub(crate) filled: Cell<u64>,
    /// The items shown, as indices into `items`, best first.
    pub(crate) shown: RefCell<Vec<usize>>,
    /// Where the word being completed starts, in UTF-16 code units.
    pub(crate) start: Cell<usize>,
    /// Where the cursor was when the list last followed it; a move anywhere else closes the list.
    pub(crate) followed: Cell<usize>,
    /// The server said that typing further needs a new list.
    pub(crate) incomplete: Cell<bool>,
    /// Counts requests, so that an answer to an older one is dropped.
    pub(crate) asked: Cell<u64>,
    pub(crate) resolved: RefCell<HashMap<usize, CompletionItem>>,
    pub(crate) resolving: RefCell<Option<Ticket>>,
    /// Each item's filter text in lower case, by its place in `items`.
    pub(crate) keys: RefCell<Vec<String>>,
    /// The last filtering: what was typed, how many items it looked at and which of them matched; typing on only
    /// looks at those again and at items that came since.
    pub(crate) matched: RefCell<(String, usize, Vec<usize>)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CompletionList` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompletionList"]
    #[ivars = ListIvars]
    pub(crate) struct CompletionList;

    unsafe impl NSObjectProtocol for CompletionList {}

    unsafe impl NSControlTextEditingDelegate for CompletionList {}

    impl CompletionList {
        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let clicked = self.ivars().table.borrow().as_ref().map(|table| table.clickedRow());
                if clicked.is_some_and(|row| row >= 0) {
                    self.accept();
                }
            });
        }
    }
);

/// The completion list on view.
#[derive(Default)]
pub(crate) struct Completion {
    pub(crate) list: RefCell<Option<Retained<CompletionList>>>,
}
