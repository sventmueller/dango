//! What the Leitstand's views show, decided without AppKit (E98): `ide_factory`'s models put into rows, lines and
//! words of the user's language, and what each view lets the user do.

#![forbid(unsafe_code)]

pub mod automation;
pub mod board;
pub mod change;
pub mod detail;
pub mod draft;
pub mod faults;
pub mod list;
pub mod metrics;
pub mod ranks;
pub mod services;
pub mod settings;
pub mod setup;
pub mod words;

#[cfg(test)]
mod testing;
