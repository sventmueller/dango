//! The model of an app's windows without AppKit: windows hold workspaces, workspaces hold tabs, and each tab is a
//! window of its workspace's native tab group. It decides what a close asks and ends, how windows come together as
//! tab groups, which tab and workspace come forward, which panel shows, what the sidebars follow and when the windows
//! of a workspace off screen go; the apps carry it out on their windows. Where they differ, a [`Policy`] says how.

#![forbid(unsafe_code)]

pub mod closing;
pub mod departures;
pub mod frames;
pub mod groups;
pub mod order;
pub mod ordered;
pub mod panels;
pub mod policy;
pub mod sidebar;
pub mod tabs;
pub mod windows;

pub use ordered::{Keyed, Ordered};
pub use policy::{LastTab, Policy, Trust};
