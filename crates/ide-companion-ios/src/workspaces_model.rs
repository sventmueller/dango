//! What the first screen knows and decides, without UIKit: the snapshots it was brought, the sections and rows they make,
//! and what a path or a notification opens in them.

pub(crate) mod listing;
pub(crate) mod opening;
pub(crate) mod records;

#[cfg(test)]
pub(crate) mod samples;
