//! Texts a model writes for the user, such as a commit message (E88) or a rewritten passage of a file (E571): which
//! model writes, whether the user allowed its provider, what the check for secrets lets out, and how the text gets
//! there and back. What differs between the texts is a [`Purpose`]; what the app around knows comes through
//! [`Surroundings`].
//!
//! Nothing here asks the user anything: the caller asks for the consent [`Source::consent_id`] names and keeps it
//! with [`Purpose::consent`], and hands on only text the check passed.

mod claude;
pub mod consent;
mod purpose;
pub mod rewrite;
pub mod secrets;
mod source;
#[cfg(test)]
mod testing;

pub use ide_agent::ModelChoice;
pub use purpose::{Answer, CLAUDE, Ended, Failure, Purpose, Surroundings, Words, Writer};
pub use source::Source;
