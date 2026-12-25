//! The self-test's hooks of `output.rs`.

use objc2_app_kit::NSTextView;

use super::*;

/// What the field of an alert showing `text` holds, whether its text view is a stop of the key view loop, and where its
/// selection starts; first shows the alert as [`show_text`] does, without running it.
pub fn output_field(mtm: MainThreadMarker, text: &str) -> (String, bool, usize) {
    show_text(mtm, "", text);
    let scroll = field(mtm, text);
    let Some(document) = scroll.documentView() else {
        return (String::new(), true, usize::MAX);
    };
    let Some(view) = document.downcast_ref::<NSTextView>() else {
        return (String::new(), true, usize::MAX);
    };
    (
        view.string().to_string(),
        view.canBecomeKeyView(),
        view.selectedRange().location,
    )
}
