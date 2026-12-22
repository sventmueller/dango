//! What the crates of Dango's server (docs/phase-22.md) and its client share: where a connection comes from, the lists
//! clients read by revision, the journal of kept files, the limits and order of the messages on a connection, and the
//! seats of a listener.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod journal;
pub mod limits;
pub mod origin;
pub mod roster;
pub mod seats;
pub mod send_order;
