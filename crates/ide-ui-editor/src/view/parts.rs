//! What the view and the parts below others ask of those above them, which know them already.

use std::path::Path;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2_app_kit::{NSColor, NSMenuItem, NSScrollView, NSView};
use objc2_foundation::{NSPoint, NSRect};

use super::{EditorTextView, State};
use crate::followers;
use crate::held::writes::Manner;

/// One thing that follows the text of an editor.
pub(crate) type Follower = followers::Follower<EditorTextView>;

/// The parts of the editor as the view has them, given to each view when it is made.
pub(crate) trait Parts {
    /// Everything that follows the text of an editor.
    fn followers(&self) -> &'static [Follower];
    /// The parts that the app's features built in.
    fn extras(&self) -> &'static [&'static dyn Extra];
    /// The whole text of `view` is about to be replaced: what sat on places of the old one goes.
    fn text_replaced(&self, view: &EditorTextView);
    /// Changes of the document that Vim did not make are about to go into `view`.
    fn model_changes(&self, view: &EditorTextView);
    /// The columns beside the text of `view` and the headers over it are to be drawn again.
    fn redraw_columns(&self, view: &EditorTextView);
    /// The marks of what changed since the last commit are found anew.
    #[cfg(feature = "blame")]
    fn marks_changed(&self, view: &EditorTextView);
    /// A parse found the text objects of `view`.
    #[cfg(feature = "syntax")]
    fn objects_found(&self, view: &EditorTextView);
    /// `lines` of `view` have other colours than before.
    #[cfg(feature = "syntax")]
    fn recoloured(&self, view: &EditorTextView, lines: &[std::ops::Range<usize>]);
    /// The symbols of `view` moved while its folds stayed.
    #[cfg(feature = "syntax")]
    fn outline_moved(&self, view: &EditorTextView);
    /// The document of `view` was written by a save of this `manner`, to `new_path` where the user picked another file.
    fn saved(&self, view: &EditorTextView, new_path: Option<&Path>, manner: Manner);
    /// A write of `view` met a file changed on disk.
    fn changed_on_disk(&self, view: &EditorTextView);
    /// The write of `view` that ran is over, and another may run already.
    fn writes_ended(&self, view: &EditorTextView);
    /// Adds the editor's own controls to the `stack` of the status bar below `view`.
    #[cfg(not(feature = "lsp"))]
    fn status_items(&self, view: &EditorTextView, stack: &objc2_app_kit::NSStackView);
}

/// A part that an app leaves out with its feature, as the rest of the editor reaches it: what is told to more than one
/// such part, or from more than one place, and what only such a part answers. Each does what concerns it.
pub(crate) trait Extra: Sync {
    /// The column a new `view`, which scrolls in `scroll`, gets left of its line numbers.
    fn left_column(&self, _scroll: &NSScrollView, _view: &EditorTextView) -> Option<Retained<NSView>> {
        None
    }
    /// The column a new `view`, which scrolls in `scroll`, gets right of its text.
    fn right_column(&self, _scroll: &NSScrollView, _view: &EditorTextView) -> Option<Retained<NSView>> {
        None
    }
    /// The lines a new `view`, which scrolls in `scroll`, gets over the top of its text.
    fn top_lines(&self, _scroll: &NSScrollView, _view: &EditorTextView) -> Option<Retained<NSView>> {
        None
    }
    /// The file of `view` shows, or it is another one than before.
    fn opened(&self, _view: &EditorTextView) {}
    /// The text of `view` was saved in `manner`.
    fn saved(&self, _view: &EditorTextView, _manner: Manner) {}
    /// The document of `view` has a language, or another one than before.
    fn language_changed(&self, _view: &EditorTextView) {}
    /// The text of `view` has another size.
    fn font_changed(&self, _view: &EditorTextView) {}
    /// The keyboard sent `command` to `view`; whether the part took it.
    fn command(&self, _view: &EditorTextView, _command: Sel) -> bool {
        false
    }
    /// The selection of `view` moved.
    fn selection_moved(&self, _view: &EditorTextView) {}
    /// The selection of `view` moved at least once since the last frame.
    fn selection_settled(&self, _view: &EditorTextView) {}
    /// `view` scrolled.
    fn scrolled(&self, _view: &EditorTextView) {}
    /// TextKit laid out the lines of `view` on screen, whose places `moved` if one is another than before.
    fn laid_out(&self, _view: &EditorTextView, _moved: bool) {}
    /// What shows beside the text of `view` and over it is to be drawn again.
    fn redraw_columns(&self, _view: &EditorTextView) {}
    /// The text of `view` has other colours than before.
    fn recoloured(&self, _view: &EditorTextView) {}
    /// The symbols of `view` moved while its folds stayed.
    #[cfg(feature = "syntax")]
    fn outline_moved(&self, _view: &EditorTextView) {}
    /// The setting that switches the part, by its name.
    fn setting(&self) -> Option<&'static str> {
        None
    }
    /// The part's setting changed: what the user chose since for the open editors of `cx` no longer counts.
    fn forget(&self, _cx: &State) {}
    /// Settings changed that `view` may show.
    fn settings_changed(&self, _view: &EditorTextView) {}
    /// Whether the menu item `item` does something in `view`; `None` for one that is another part's.
    fn validate(&self, _view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
        None
    }
    /// What the part adds to the context menu of `view`.
    fn context_items(&self, _view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
        Vec::new()
    }
    /// Draws what the part shows within `dirty` of `view` over its text.
    fn draw(&self, _view: &EditorTextView, _dirty: NSRect) {}
    /// Whether what the part shows at `point` of `view` takes a click.
    fn hits(&self, _view: &EditorTextView, _point: NSPoint) -> bool {
        false
    }
    /// A click at `point` of `view`, which the part said it takes.
    fn click(&self, _view: &EditorTextView, _point: NSPoint) {}
    /// The tooltip of what the part shows at `point` of `view`.
    fn tooltip(&self, _view: &EditorTextView, _point: NSPoint) -> Option<String> {
        None
    }
    /// Where the part shows something in `view` that has a tooltip or takes a click, with which of both it is.
    fn offers(&self, _view: &EditorTextView) -> Vec<(NSRect, bool, bool)> {
        Vec::new()
    }
    /// The dots the part puts before the line numbers of `view`.
    fn line_dots(&self, _view: &EditorTextView) -> Option<Rc<dyn LineDots>> {
        None
    }
    /// The line of `view` whose number a light bulb covers.
    fn bulb_line(&self, _view: &EditorTextView) -> Option<usize> {
        None
    }
    /// Puts the light bulb of `view` into `row` of `gutter`, its line numbers, or hides it without one.
    fn place_bulb(&self, _view: &EditorTextView, _gutter: &NSView, _row: Option<NSRect>) {}
}

/// Dots before the line numbers.
pub(crate) trait LineDots {
    /// The colour of the dot of `line`, counted from 0, and what its tooltip says.
    fn at(&self, line: usize) -> Option<(Retained<NSColor>, &str)>;
}
