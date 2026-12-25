//! A run's output, such as a test's, in a scrolling field of an alert.

use ide_ui_common::alert::{Alert, text};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSScrollView;
use objc2_foundation::NSSize;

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
fn field(mtm: MainThreadMarker, output: &str) -> Retained<NSScrollView> {
    text::field(mtm, NSSize::new(560.0, 320.0), &crate::code_font(11.0), output, None)
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
