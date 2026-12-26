//! The completion list on view and the snippet being filled in.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use ide_document::{Change, Revision};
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

use super::marks::follow;

/// How far typing may take the cursor from where a request was made, in UTF-16 code units.
const TYPED_MOST: usize = 200;

/// The tab stops of an inserted snippet still to visit, in order, each with every place that repeats it; the last is
/// where the cursor ends.
pub(crate) struct Session {
    pub(crate) stops: Vec<Vec<Range<usize>>>,
    /// The snippet's text, in UTF-16 code units; the session ends once the selection leaves it.
    pub(crate) within: Range<usize>,
}

impl Session {
    /// Keeps the stops and the snippet's range on their text; what is typed at either end of the snippet joins it.
    pub(crate) fn shift(&mut self, change: &Change) {
        for place in self.stops.iter_mut().flatten() {
            follow(place, change);
        }
        let old = &change.utf16;
        if self.within.start <= old.start && old.end <= self.within.end {
            self.within.end = self.within.end - old.len() + change.text_utf16;
        } else {
            follow(&mut self.within, change);
        }
    }

    pub(crate) fn holds(&self, selection: &Range<usize>) -> bool {
        self.within.start <= selection.start && selection.end <= self.within.end
    }
}

/// Whether `c` belongs to a word that completion replaces.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// A selection of a text at one of its revisions, in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) revision: Revision,
    pub(crate) at: usize,
    pub(crate) length: usize,
}

/// How a selection stands to the place a request was made for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    /// Nothing or only a word's characters were typed since.
    Here,
    /// This was typed since, which only a snippet's prefix may go on with.
    Punctuated(String),
    Gone,
}

/// How the selection `now` stands to `asked`; `between` gives the text of a range of the text as it is now.
pub(crate) fn stand(asked: Place, now: Place, between: impl FnOnce(Range<usize>) -> String) -> Stand {
    if now.revision == asked.revision {
        return if now == asked { Stand::Here } else { Stand::Gone };
    }
    if now.length > 0 || now.at < asked.at || now.at - asked.at > TYPED_MOST {
        return Stand::Gone;
    }
    let typed = between(asked.at..now.at);
    if typed.chars().all(is_word) {
        Stand::Here
    } else if typed.contains(['\n', '\r']) {
        Stand::Gone
    } else {
        Stand::Punctuated(typed)
    }
}

/// A request whose answers may still come, with a ticket `T` for each server asked.
pub(crate) struct Waiting<T = Ticket> {
    pub(crate) view: EditorSerial,
    pub(crate) place: Place,
    pub(crate) tickets: Vec<T>,
}

/// Puts `next` in place of the request `waiting`, whose servers are told by `cancel` to stop working on it.
pub(crate) fn supersede<T>(waiting: &RefCell<Option<Waiting<T>>>, next: Option<Waiting<T>>, cancel: impl Fn(&T)) {
    let old = waiting.replace(next);
    old.iter().flat_map(|old| &old.tickets).for_each(cancel);
}

/// Where an item of the list came from.
#[derive(Clone)]
pub(crate) enum Origin {
    /// The server of a slot, which resolves the item.
    Server(u64),
    /// A snippet file.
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
    /// The latest request, until the list closes.
    pub(crate) waiting: RefCell<Option<Waiting>>,
    /// Esc gave up a request, and AppKit may turn the same Esc into a new one.
    pub(crate) escaped: Cell<bool>,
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

#[derive(Default)]
pub(crate) struct Completion {
    pub(crate) list: RefCell<Option<Retained<CompletionList>>>,
}

#[cfg(test)]
mod tests;
