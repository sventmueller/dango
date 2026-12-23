//! The self-test's hooks of `leitstand.rs`.

use super::*;

/// Opens the AI tab on session `id` in `controller`'s window, as "Sitzung öffnen" does for an order's session.
pub(crate) fn open_session_tab(cx: &AppContext, controller: &WindowController, id: SessionId) -> bool {
    let Some(found) = ide_leitstand::probe::session_found(cx.leitstand(), id) else {
        return false;
    };
    let missed = std::rc::Rc::new(std::cell::Cell::new(false));
    let heard = std::rc::Rc::clone(&missed);
    let tab = OrderTab {
        session: found.id,
        badge: found.badge,
        title: found.title,
        sessions: tab_sessions(cx.back()),
    };
    attach_tab(cx, controller, tab, move || heard.set(true));
    !missed.get()
}
