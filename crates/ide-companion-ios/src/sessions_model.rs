//! What a workspace's screen knows and decides, without UIKit: its project's rows and its sessions, the threads asked for
//! that no list has yet, and what becomes of one that did not open.

pub(crate) mod board;
pub(crate) mod copy;
pub(crate) mod project;
pub(crate) mod rows;
pub(crate) mod unopened;

#[cfg(test)]
mod samples;
