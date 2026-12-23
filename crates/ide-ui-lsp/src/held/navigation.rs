//! The sheet of locations on view and the search about to show one.

use std::cell::RefCell;
use std::path::PathBuf;

use ide_lsp::lsp_types::Range as LspRange;
use objc2::rc::Retained;
#[cfg(feature = "selftest")]
use objc2_app_kit::NSMenu;
use objc2_foundation::NSObject;

use super::search::Searches;

/// A row of the sheet: a place, and the text of its line.
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) range: LspRange,
    pub(crate) title: String,
}

/// The sheet of locations on view.
#[derive(Default)]
pub(crate) struct LocationSheets {
    /// What its table and buttons act on, which they hold weakly.
    pub(crate) sheet: RefCell<Option<Retained<NSObject>>>,
    /// The navigation request on its way, whose answer is about to show.
    pub(crate) searches: RefCell<Searches>,
    /// The last menu of symbols, which the self-test reads instead of tracking it.
    #[cfg(feature = "selftest")]
    pub(crate) symbols: RefCell<Option<Retained<NSMenu>>>,
}
