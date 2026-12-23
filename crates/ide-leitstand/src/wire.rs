//! The calls of `ide-leitstand-wire`, and the runtime's answers to them.

mod served;

pub use ide_leitstand_wire::*;
pub use served::Served;

#[cfg(test)]
mod tests;
