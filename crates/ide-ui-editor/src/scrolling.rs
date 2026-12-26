//! What follows the text as it scrolls, with one observer for all of it.

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSViewBoundsDidChangeNotification};

use crate::ruler::LineNumbers;
use crate::util::constant;
use crate::view::EditorTextView;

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
    crate::whitespace::redraw(view);
    for extra in view.parts().extras() {
        extra.scrolled(view);
    }
}
