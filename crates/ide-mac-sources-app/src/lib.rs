//! „Dango Mac-Quellen“ (docs/phase-44.md, E640–E642, V8, R258): the one program with macOS's leave for the user's
//! messages, calendar, reminders and contacts. launchd starts it, so macOS counts the leave to it and not to the
//! server, whose agents would share it. What it answers is in `ide_mac_sources::desk`; here is what only a program of
//! its own needs.

#![cfg(target_os = "macos")]

pub mod apple;
pub mod caller;
pub mod hull;
pub mod link;
pub mod window;
