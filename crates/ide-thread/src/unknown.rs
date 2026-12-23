//! Kinds a newer version added (E462), as [`ide_core::unknown`] keeps them.

pub use ide_core::unknown::{Read, Tagged, Unknown};

#[cfg(test)]
mod tests;
