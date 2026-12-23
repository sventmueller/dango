//! What the thread screen knows and decides, without UIKit: each type owns one part of its state and the rules over it,
//! and the screen in `thread` shows what they say.

pub(crate) mod chips;
pub(crate) mod clock;
pub(crate) mod draft;
pub(crate) mod heading;
pub(crate) mod listing;
pub(crate) mod notes;
pub(crate) mod photos;
pub(crate) mod pictures;
pub(crate) mod reading;
pub(crate) mod requests;
pub(crate) mod rows;
pub(crate) mod sending;
pub(crate) mod tasks;

#[cfg(test)]
mod samples;
