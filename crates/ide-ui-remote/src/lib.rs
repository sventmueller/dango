//! Workspaces on another machine (E25, E217): their terminals and agents run there over the system's OpenSSH. Each has
//! a folder on this Mac, which its tabs and agents start in, and beside it a folder of stand-ins for the agent programs
//! installed there; one connection carries everything. The app keeps its [`Remotes`] and is reached as [`Host`].

mod ask;
mod host;
mod remote;
mod sheet;

pub use host::{Host, Passwords, Read, install};
pub use remote::{Remote, Remotes};
