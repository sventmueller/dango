//! The crate's one surface for the app's self-test: what the microphone controls and the menu item show as plain data,
//! what the self-test does with them as a click, fn or the menu bar does, and the microphone and engine it plays. The
//! hooks behind it live in each file's `selftest_probe` module.

pub use crate::hub::selftest_probe::selftest::*;
