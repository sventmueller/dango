//! The self-test's hooks of `leitstand.rs`.

use super::*;

/// Opens the AI tab on session `id` in `controller`'s window, as "Sitzung öffnen" does for an order's session.
pub(crate) fn open_session_tab(cx: &AppContext, controller: &WindowController, id: SessionId) -> bool {
    let found = cx.leitstand().session_found(id);
    found.is_some_and(|found| attach_tab(cx, controller, found))
}
