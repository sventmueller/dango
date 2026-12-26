//! The views around and over the text of an editor.

use std::cell::{Cell, RefCell};

use objc2::DowncastTarget;
use objc2::rc::{Retained, Weak};
use objc2::runtime::NSObject;
use objc2_app_kit::{NSSplitView, NSView};

use crate::held::conflict::Bar;
use crate::held::format_bar::FormatBar;

/// The place of a view around or over the text, which holds it weakly; the part that put it there finds it as its own
/// class.
#[derive(Default)]
pub(crate) struct Slot(RefCell<Option<Weak<NSView>>>);

impl Slot {
    pub(crate) fn put(&self, view: &NSView) {
        *self.0.borrow_mut() = Some(Weak::from(view));
    }

    pub(crate) fn find<V: DowncastTarget>(&self) -> Option<Retained<V>> {
        self.view()?.downcast().ok()
    }

    /// Marks the whole view for drawing.
    pub(crate) fn redraw(&self) {
        if let Some(view) = self.view() {
            view.setNeedsDisplay(true);
        }
    }

    /// Marks the whole view for drawing while it is wide enough to show.
    #[cfg(any(feature = "blame", feature = "minimap"))]
    pub(crate) fn redraw_shown(&self) {
        if let Some(view) = self.view().filter(|view| view.frame().size.width > 0.0) {
            view.setNeedsDisplay(true);
        }
    }

    fn view(&self) -> Option<Retained<NSView>> {
        self.0.borrow().as_ref().and_then(Weak::load)
    }
}

/// The views an editor has around and over its text.
#[derive(Default)]
pub(crate) struct Around {
    /// The line number column, redrawn when lines change.
    pub(crate) gutter: Slot,
    pub(crate) whitespace: Slot,
    /// The column of who changed which line last, which `blame.column` shows and hides (E86).
    #[cfg(feature = "blame")]
    pub(crate) blame: Slot,
    /// The minimap beside it (E107).
    #[cfg(feature = "minimap")]
    pub(crate) minimap: Slot,
    /// The rewriting of its selection with a model, whose panel lies over the text (E571).
    #[cfg(feature = "rewrite")]
    pub(crate) rewrite: RefCell<crate::held::rewrite::State>,
    /// The header lines held at its top (E108).
    #[cfg(feature = "sticky")]
    pub(crate) sticky: Slot,
    /// What is drawn over the text: fold placeholders and the further carets.
    pub(crate) overlay: Slot,
    /// The bar above the editor.
    pub(crate) bar: RefCell<Option<Bar>>,
    /// The format bar of a Markdown document, where every editor has its own.
    pub(crate) format: RefCell<Option<FormatBar>>,
    /// The remark in the status bar below the editor, where no language server has a bar.
    #[cfg(not(feature = "lsp"))]
    pub(crate) note: RefCell<Option<Retained<objc2_app_kit::NSTextField>>>,
    /// The line number column, the minimap and the sticky headers draw again on the next turn of the run loop.
    pub(crate) due: Cell<bool>,
    /// The split between the text and what the app shows beside it, such as a Markdown preview, where every editor has
    /// room for it.
    pub(crate) split: RefCell<Option<Weak<NSSplitView>>>,
    /// The sheet of its local history while it shows.
    pub(crate) history: RefCell<Option<Retained<NSObject>>>,
}
