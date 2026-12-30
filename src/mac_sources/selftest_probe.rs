//! What the self-test reads of the Mac's sources, kept out of its production code.

use crate::window::AppContext;

/// The addresses that would have opened in System Settings, Messages or WhatsApp, the latest last.
pub(crate) fn opened_outside(cx: &AppContext) -> Vec<String> {
    cx.mac_sources().opened.borrow().clone()
}

/// The addresses that would have opened in System Settings for the use of the Mac, the latest last.
pub(crate) fn opened_for_control(cx: &AppContext) -> Vec<String> {
    cx.mac_control().opened.borrow().clone()
}
