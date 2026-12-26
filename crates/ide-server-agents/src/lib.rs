//! The agent sessions of Dango's server (docs/phase-22.md): the registry with what the server keeps beside it
//! ([`agents`]), what the server's own parts ask of a session ([`sessions`]) and what outlives a restart
//! (docs/phase-30.md), the prompts it answers for until their agent took them ([`kept_prompts`]) and the calls a Mac
//! client sent under an id of their own, each run once ([`run_once`]).

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod agents;
pub mod kept_prompts;
mod naming;
pub mod run_once;
pub mod sessions;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use naming::{name_of, shown_user_text};
