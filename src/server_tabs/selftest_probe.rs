//! The self-test's hooks of `server_tabs.rs`.

use crate::context::AppContext;

/// Whether view `id` waits for its folder to be trusted.
pub(crate) fn is_locked(cx: &AppContext, id: u64) -> bool {
    cx.server_tabs().locked.borrow().contains(&id)
}
