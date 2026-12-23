//! The self-test's hooks of `presence.rs`.

use super::*;

/// Has `view` take the focus as in a key window, which a self-test app that never activates does not get.
pub(crate) fn take_focus(view: &TerminalView) {
    crate::held::presence::model::pin(&view.ivars().presence.focus);
    view.with_session(|session| session.focus(true));
}
