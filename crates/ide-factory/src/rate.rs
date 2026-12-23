//! The first-pass rate routing's tie-break reads (E180).

use serde::Serialize;

/// How many orders a first-pass rate must rest on before routing's tie-break uses it, and how many orders a folder
/// needs before a scout proposes rules (B47).
pub const MIN_ORDERS: u32 = 5;

/// A first-pass rate with the number of orders it rests on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, serde::Deserialize)]
pub struct Rate {
    /// The share from 0 to 1.
    pub rate: f64,
    /// The eligible orders.
    pub orders: u32,
}

impl Rate {
    /// Whether it rests on at least [`MIN_ORDERS`] orders.
    pub fn sound(&self) -> bool {
        self.orders >= MIN_ORDERS
    }
}
