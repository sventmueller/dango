//! What the crates of Dango's server (docs/phase-22.md) and its client share: where a connection comes from, the
//! connected clients, the lists they read by revision, the calls that run once with the journal of their file, the
//! files of which only the latest state counts, the limits and order of the messages on a connection, and the seats of a
//! listener.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod clients;
pub mod journal;
pub mod kept_calls;
pub mod latest;
pub mod limits;
pub mod origin;
pub mod roster;
pub mod seats;
pub mod send_order;
