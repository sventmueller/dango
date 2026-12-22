//! The crate's one surface for the app's self-test: what it reads of the browser tabs as plain data, and what it does
//! with them as their buttons, fields and dialogs do. The hooks behind it live in each file's `selftest_probe` module.

pub use crate::selftest_probe::*;
