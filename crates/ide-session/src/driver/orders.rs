//! What a driver knows of the work order its session works on (E173): an order's session takes no message into the
//! running turn and fails a turn without its checkpoint.

use super::Driver;
use crate::order::Order;

impl Driver {
    /// The work order the session works on; `None` for the user's session.
    pub fn order(&self) -> Option<&Order> {
        self.order.as_ref()
    }

    /// Whether the session works for the user rather than an order.
    pub(super) fn for_user(&self) -> bool {
        self.order.is_none()
    }
}
