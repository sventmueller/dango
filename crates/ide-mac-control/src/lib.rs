//! How agents look at and use other apps of the user's Mac (docs/phase-45.md, E655–E664). Only the small program
//! `ide-mac-control-app` does so, with rights of macOS's that are its own; the server asks it what [`wire`] holds.

#![deny(clippy::indexing_slicing)]

pub mod care;
pub mod keys;
pub mod settings;
#[cfg(any(feature = "testing", test))]
pub mod stand_in;
pub mod tree;
pub mod wire;

/// The program that uses the apps, as the server reaches it.
pub trait Helper: Send + Sync {
    /// Asks it `request` and waits for the answer.
    fn ask(&self, request: &wire::Request) -> Result<wire::Answer, wire::Refused>;
}
