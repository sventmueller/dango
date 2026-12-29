//! What the central workspace reads of the user's Mac (docs/phase-44.md, E640–E642, V7, V8, R258–R260): iMessage and
//! WhatsApp from the files their apps keep, calendar, reminders and names through Apple's interfaces.
//!
//! Only the small program `ide-mac-sources-app` reads them, with macOS's leave that is its own; the [`desk`] in it
//! answers fixed questions and nothing else. The server asks it what [`wire`] holds. The user
//! chooses the chats in a window of that program, so no request of the server changes the choice.

#![deny(clippy::indexing_slicing)]

#[cfg(any(feature = "reader", test))]
pub mod apple;
#[cfg(any(feature = "reader", test))]
mod body;
#[cfg(any(feature = "reader", test))]
pub mod choice;
#[cfg(any(feature = "reader", test))]
pub mod desk;
pub mod draft;
#[cfg(any(feature = "reader", test))]
mod layout;
#[cfg(any(feature = "reader", test))]
pub mod log;
#[cfg(any(feature = "reader", test))]
pub mod messages;
#[cfg(any(feature = "reader", test))]
pub mod people;
pub mod settings;
pub mod signed;
#[cfg(any(feature = "testing", test))]
pub mod stand_in;
pub mod wire;
pub mod words;

/// The program that reads the sources, as the server reaches it.
pub trait Helper: Send + Sync {
    /// Asks it `request` and waits for the answer; a question of macOS to the user counts into the wait.
    fn ask(&self, request: &wire::Request) -> Result<wire::Answer, wire::Refused>;
}
