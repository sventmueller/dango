//! The workspace with the role `central`, which a server keeps apart from its projects (docs/phase-43.md, E620):
//! [`Book`] keeps its id and which projects it sees, [`overview`] puts together what waits, runs and comes next in
//! them, [`wire`] is what a client asks of it, and [`model`] says what the app draws. Its conversation lies in
//! [`history`], what it remembers in [`memory`], what it wrote for others in [`drafts`] and what it does by itself in
//! [`plans`], all sealed by [`seal`]; [`right`] says whether it may work here, and [`carry`] takes it to another server;
//! [`words`] judges what the user said themself and [`speech`] what they may have done by their voice, [`tools`] lists
//! what its agent may call, and [`prompt`] is what that agent is told. All but [`wire`], [`model`], [`words`] and
//! [`speech`] needs the feature `server`, which the iPhone's app leaves out.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

#[cfg(feature = "server")]
mod book;
#[cfg(feature = "server")]
pub mod carry;
#[cfg(feature = "server")]
pub mod drafts;
#[cfg(feature = "server")]
pub mod history;
#[cfg(feature = "server")]
pub mod memory;
pub mod model;
#[cfg(feature = "server")]
pub mod overview;
#[cfg(feature = "server")]
pub mod plans;
#[cfg(feature = "server")]
pub mod prompt;
#[cfg(feature = "server")]
pub mod right;
#[cfg(feature = "server")]
pub mod seal;
#[cfg(feature = "server")]
pub mod sources;
pub mod speech;
#[cfg(feature = "server")]
pub mod tools;
pub mod wire;
pub mod words;

#[cfg(feature = "server")]
pub use book::{Book, credential_folders, holds_credentials};
