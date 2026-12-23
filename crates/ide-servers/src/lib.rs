//! The servers the app is a client of, without a window (docs/phase-25.md, E385): the ones the user added with where
//! each stands (`added`) and how one is reached over ssh (`connect`), the workspaces this Mac's server lists
//! (`listed`), why a call to a server has no answer (`failure`), and what runs in front in the server's terminals
//! (`terminals`).

#![forbid(unsafe_code)]

pub mod added;
pub mod connect;
pub mod failure;
pub mod listed;
pub mod terminals;
