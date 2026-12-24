//! How wide the lines of an editor run: to the edge of what shows, or on to the right.

use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSScrollView;
use objc2_foundation::{NSPoint, NSSize};

use crate::util::constant;
use crate::view::EditorTextView;

/// Wraps the long lines of `view`, or lets them run on to the right again.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn toggle_wrap(view: &EditorTextView) {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    let Some(container) = (unsafe { view.textContainer() }) else {
        return;
    };
    set_wrap(view, !container.widthTracksTextView());
}

/// Wraps long lines at the view's edge, or lets them run on to the right.
pub(crate) fn set_wrap(view: &EditorTextView, wrap: bool) {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    let Some(container) = (unsafe { view.textContainer() }) else {
        return;
    };
    container.setWidthTracksTextView(wrap);
    if !wrap {
        container.setContainerSize(NSSize::new(1.0e7, f64::MAX));
    }
    view.setHorizontallyResizable(!wrap);
    if let Some(scroll) = view.enclosingScrollView() {
        scroll.setHasHorizontalScroller(!wrap);
    }
    fit_width(view);
}

/// Wraps the text of `view`, newly opened, where the setting or its language says so.
pub(crate) fn opened(view: &EditorTextView) {
    let wrap = view.cx().editor().wrap.get_or_read(|| crate::host::settings().wrap);
    if wrap || is_prose(view) {
        set_wrap(view, true);
    }
}

/// Markdown is prose, whose paragraphs are single long lines; VS Code wraps it by default as well.
pub(crate) fn is_prose(view: &EditorTextView) -> bool {
    view.document()
        .language()
        .is_some_and(ide_document::syntax::Language::is_markdown)
}

/// Keeps a wrapping view as wide as its scroll view shows, whenever that changes size.
pub(crate) fn follow_width(scroll: &NSScrollView, view: &EditorTextView) {
    let clip = scroll.contentView();
    clip.setPostsFrameChangedNotifications(true);
    let name = constant!(objc2_app_kit::NSViewFrameDidChangeNotification);
    let editor = Weak::from(view);
    let watch = crate::util::observe(view.mtm(), name, Some(&clip), move |_| {
        if let Some(editor) = editor.load() {
            fit_width_soon(&editor);
        }
    });
    view.ivars().watches.borrow_mut().push(watch);
    fit_width(view);
}

/// Lets a wrapping view take its scroll view's width in its next layout pass, before TextKit lays out the lines on
/// screen there, so that it wraps once per frame however often a drag changed the size before (SN-S3).
fn fit_width_soon(view: &EditorTextView) {
    if !wraps(view) || view.ivars().due.width.replace(true) {
        return;
    }
    view.setNeedsLayout(true);
    // A view outside a window gets no layout pass.
    view.later(objc2::sel!(ideFitWidthDue), 0.0);
}

/// `fit_width` if `fit_width_soon` asked for it since.
pub(crate) fn fit_width_due(view: &EditorTextView) {
    if view.ivars().due.width.replace(false) {
        fit_width(view);
    }
}

/// The window's live resize ended: the view takes its final width at once, and what was left for the end of the drag,
/// such as laying out the whole text for a jump (`place::lay_out_whole`), follows when asked for.
pub(crate) fn resize_ended(view: &EditorTextView) {
    view.ivars().due.width.set(false);
    fit_width(view);
}

/// Gives a wrapping view the width its scroll view shows, at its left edge, so lines wrap where the view ends; a text
/// view only follows its own frame, which nothing else narrows.
pub(crate) fn fit_width(view: &EditorTextView) {
    if !wraps(view) {
        return;
    }
    let Some(scroll) = view.enclosingScrollView() else {
        return;
    };
    let width = scroll.contentSize().width;
    let frame = view.frame();
    if (frame.size.width - width).abs() > 0.5 {
        view.setFrameSize(NSSize::new(width, frame.size.height));
    }
    let clip = scroll.contentView();
    let origin = clip.bounds().origin;
    if origin.x != 0.0 {
        clip.scrollToPoint(NSPoint::new(0.0, origin.y));
        scroll.reflectScrolledClipView(&clip);
    }
}

/// Whether long lines wrap at the view's edge.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn wraps(view: &EditorTextView) -> bool {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    unsafe { view.textContainer() }.is_some_and(|c| c.widthTracksTextView())
}
