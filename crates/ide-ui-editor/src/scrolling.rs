//! What follows the text as it scrolls, with one observer for all of it.

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSViewBoundsDidChangeNotification};

use crate::ruler::LineNumbers;
use crate::util::constant;
use crate::view::EditorTextView;

/// Marks what draws from the fragments for drawing; AppKit draws each at most once per frame. The line numbers are
/// not among them: they scroll what they drew and draw only what comes into view.
pub(crate) fn redraw_beside(view: &EditorTextView) {
    crate::whitespace::redraw(view);
    crate::blame_column::redraw(view);
}

/// Tells everything that follows `view`'s scrolling, with one observer for all of them, as `scroll` scrolls.
pub(crate) fn follow(scroll: &NSScrollView, view: &EditorTextView) {
    let clip = scroll.contentView();
    clip.setPostsBoundsChangedNotifications(true);
    let editor = Weak::from(view);
    let name = constant!(NSViewBoundsDidChangeNotification);
    let watch = crate::util::observe(view.mtm(), name, Some(&clip), move |_| {
        if let Some(editor) = editor.load() {
            scrolled(&editor);
        }
    });
    view.ivars().watches.borrow_mut().push(watch);
}

fn scrolled(view: &EditorTextView) {
    let _interval = ide_core::signpost::begin(ide_core::signpost::name!("scroll"));
    let gutter: Option<Retained<LineNumbers>> = view.ivars().around.gutter.find();
    if let Some(gutter) = gutter {
        gutter.follow(view);
    }
    redraw_beside(view);
    crate::minimap::redraw(view);
    crate::sticky::scrolled(view);
    crate::lsp::scrolled(view);
    crate::rewrite::scrolled(view);
}
