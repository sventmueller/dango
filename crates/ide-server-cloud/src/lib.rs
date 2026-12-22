//! The parts of the server's iPhone bridge over CloudKit (docs/phase-22.md, stage 5) that need no hub: what the bridge
//! needs of iCloud ([`store`]), the commands it runs once ([`run_once`]), how it answers them ([`outcome`]), the
//! threads as the iPhone reads them ([`view`]), the images it carries ([`images`]), what it keeps fresh
//! ([`slow_cache`]) and the hash of its ids ([`stable_hash`]).

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod images;
pub mod outcome;
pub mod run_once;
pub mod slow_cache;
pub mod stable_hash;
pub mod store;
pub mod view;
