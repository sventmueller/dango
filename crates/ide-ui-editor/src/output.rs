//! A run's output, such as a test's, in a scrolling field of an alert.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSScrollView, NSTextView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};

use crate::util::ns;
use ide_ui_common::alert::Alert;

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `OutputView` does not implement Drop.
    /// A text view the key view loop passes over: macOS centres the first key view of a window that opens, which
    /// scrolled an alert's long output to its middle. A click still selects in it.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEOutputView"]
    struct OutputView;

    unsafe impl NSObjectProtocol for OutputView {}

    impl OutputView {
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            false
        }
    }
);

/// Shows `text`, such as a test run's output, in a scrolling field of an alert titled `message`.
pub fn show_text(mtm: MainThreadMarker, message: &str, text: &str) {
    let scroll = field(mtm, text);
    let alert = Alert::new(mtm, message).accessory(&scroll);
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some() {
        return;
    }
    alert.run_modal();
}

/// The scrolling field that shows `text` from its start.
fn field(mtm: MainThreadMarker, text: &str) -> Retained<NSScrollView> {
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(560.0, 320.0)),
    );
    scroll.setHasVerticalScroller(true);
    let size = scroll.contentSize();
    // SAFETY: NSTextView's initializer, called once on the newly allocated object.
    let view: Retained<OutputView> =
        unsafe { msg_send![OutputView::alloc(mtm), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), size)] };
    view.setMinSize(NSSize::new(0.0, size.height));
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setVerticallyResizable(true);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setEditable(false);
    view.setFont(Some(&super::code_font(11.0)));
    view.setString(&ns(text));
    view.setSelectedRange(NSRange::new(0, 0));
    scroll.setDocumentView(Some(&view));
    scroll
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
