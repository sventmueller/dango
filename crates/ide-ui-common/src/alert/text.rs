//! A long text in a scrolling, read-only field for an alert, such as a run's output or a license.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSAutoresizingMaskOptions, NSFont, NSScrollView, NSTextView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};

use crate::ui_size;
use crate::util::ns;

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `AlertText` does not implement Drop.
    /// A text view the key view loop passes over: macOS centres the first key view of a window that opens, which
    /// scrolled an alert's long text to its middle. A click still selects in it.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAlertText"]
    struct AlertText;

    unsafe impl NSObjectProtocol for AlertText {}

    impl AlertText {
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            false
        }
    }
);

/// The scrolling field of `size` that shows `text` in `font` from its start, both drawn for the default interface size
/// and shown at the user's; `label` names it for VoiceOver.
pub fn field(
    mtm: MainThreadMarker,
    size: NSSize,
    font: &NSFont,
    text: &str,
    label: Option<&str>,
) -> Retained<NSScrollView> {
    let size = NSSize::new(ui_size::scaled(size.width), ui_size::scaled(size.height));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
    scroll.setHasVerticalScroller(true);
    let size = scroll.contentSize();
    // SAFETY: NSTextView's initializer, called once on the newly allocated object.
    let view: Retained<AlertText> =
        unsafe { msg_send![AlertText::alloc(mtm), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), size)] };
    view.setMinSize(NSSize::new(0.0, size.height));
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setVerticallyResizable(true);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setEditable(false);
    ui_size::set_text_font(&view, font);
    view.setString(&ns(text));
    view.setSelectedRange(NSRange::new(0, 0));
    if let Some(label) = label {
        view.setAccessibilityLabel(Some(&ns(label)));
    }
    scroll.setDocumentView(Some(&view));
    scroll
}
