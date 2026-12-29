//! What the self-test does with the sheet, kept out of its production code.

use super::*;

/// Replaces the text of the draft in the sheet `window`, as typing does; whether it shows one.
pub(crate) fn write(window: &NSWindow, text: &str) -> bool {
    fn view_in(view: &NSView) -> Option<Retained<NSTextView>> {
        if let Some(text) = view.downcast_ref::<NSTextView>() {
            return Some(text.retain());
        }
        view.subviews().iter().find_map(|part| view_in(&part))
    }
    let view = window.contentView().and_then(|content| view_in(&content));
    view.inspect(|view| view.setString(&ns(text))).is_some()
}
