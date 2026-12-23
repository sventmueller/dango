//! What a tab keeps of Plan+ between updates of its thread.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

/// What Plan+ keeps between updates of the thread: the requests allowed already, which the thread may still show as
/// waiting until the session's answer is in, and whether the user approved a plan and the session is not in
/// `bypassPermissions` yet.
#[derive(Default)]
pub(crate) struct PlanPlus {
    pub(crate) allowed: RefCell<HashSet<String>>,
    pub(crate) leaving: Cell<bool>,
}
