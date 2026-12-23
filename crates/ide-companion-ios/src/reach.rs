//! What is known of whether the product answers on each Mac.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// When Dango last answered on each Mac, by the Mac's prefix.
#[derive(Default)]
pub(crate) struct Reach {
    pub(crate) seen: RefCell<HashMap<String, f64>>,
    /// Whether the times were read since the app came to the front, before which nothing is known.
    pub(crate) known: Cell<bool>,
    /// A read is on its way.
    pub(crate) reading: Cell<bool>,
    /// Which Macs answered by the last read the screens were told of.
    pub(crate) fresh: RefCell<Option<HashMap<String, bool>>>,
}
