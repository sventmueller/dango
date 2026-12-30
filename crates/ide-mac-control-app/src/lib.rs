//! „Dango Mac-Bedienung“ (docs/phase-45.md, E655–E661): the one program with macOS's leave to use other apps. launchd
//! starts it, so macOS counts the leave to it and not to the server, whose agents would share it. What the server asks
//! is in `ide_mac_control::wire`.

#![cfg(target_os = "macos")]

mod act;
mod apps;
mod ax;
pub mod desk;
mod input;
mod layout;
pub mod link;
mod look;
pub mod panel;
mod picture;

/// What the program reads below the home folder in its hull: the names of the apps that lie there.
pub const READS: &[&str] = &["Applications"];
