//! The self-test's hooks of `server_link.rs`.

use crate::window::AppContext;

/// Keeps the server running when this self-test app quits, for a scenario whose next launch joins what it left.
pub(crate) fn keep_server_on_quit(cx: &AppContext) {
    cx.server().keep.set(true);
}
