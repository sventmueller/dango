//! The crate's one surface for the app's self-test: what it reads of the previews as plain data, what it does with
//! them, and what it asks of the decoding service. The hooks behind it live in each file's `selftest_probe` module.

pub use crate::selftest_probe::selftest::*;
