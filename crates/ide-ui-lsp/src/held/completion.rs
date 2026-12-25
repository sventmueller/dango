//! The completion list on view and the snippet being filled in.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use ide_lsp::lsp_types::CompletionItem;
use ide_lsp::{Completions, Ticket};
use ide_snippets::Template;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSControlTextEditingDelegate, NSPanel, NSTableView};
use objc2_foundation::NSObjectProtocol;

/// The tab stops of an inserted snippet still to visit, in order, each with every place that repeats it; the last is
/// where the cursor ends.
pub(crate) struct Session {
    pub(crate) stops: Vec<Vec<Range<usize>>>,
}

/// Where an item of the list came from.
#[derive(Clone)]
pub(crate) enum Origin {
    /// The server of a slot, which resolves the item (E140).
    Server(u64),
    /// A snippet file (E544).
    Snippet(Arc<Template>),
}

impl Origin {
    pub(crate) fn is_snippet(&self) -> bool {
        matches!(self, Origin::Snippet(_))
    }
}

/// What one source answers a request with.
pub(crate) struct Answer {
    pub(crate) items: Vec<CompletionItem>,
    /// Where each item came from, by its place in `items`.
    pub(crate) origins: Vec<Origin>,
    /// Whether typing further needs a new answer.
    pub(crate) incomplete: bool,
}

impl Answer {
    pub(crate) fn of_server(origin: &Origin, completions: Completions) -> Answer {
        Answer {
            origins: vec![origin.clone(); completions.items.len()],
            items: completions.items,
            incomplete: completions.incomplete,
        }
    }
}

#[derive(Default)]
pub(crate) struct ListIvars {
    pub(crate) panel: RefCell<Option<Retained<NSPanel>>>,
    pub(crate) table: RefCell<Option<Retained<NSTableView>>>,
    /// The editor it completes in, by its serial.
    pub(crate) view: Cell<Option<EditorSerial>>,
    pub(crate) items: RefCell<Vec<CompletionItem>>,
    /// Where each item came from, by its place in `items`.
    pub(crate) origins: RefCell<Vec<Origin>>,
    /// The next answer replaces the servers' items alone, as it answers a server's wish to be asked again.
    pub(crate) keeps_snippets: Cell<bool>,
    /// The text selected when the user asked for the list, which a snippet may put into its own.
    pub(crate) selected: RefCell<String>,
    /// The request whose items the list holds; later answers to it are added, not put in place.
    pub(crate) filled: Cell<u64>,
    /// The items shown, as indices into `items`, best first.
    pub(crate) shown: RefCell<Vec<usize>>,
    /// Where the word being completed starts, in UTF-16 code units.
    pub(crate) start: Cell<usize>,
    /// The selection's place and length when the list last followed it; any other closes the list.
    pub(crate) followed: Cell<(usize, usize)>,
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
