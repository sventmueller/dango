//! „Dango Mac-Quellen“ (docs/phase-44.md, E640–E642, V8, R258): the one program with macOS's leave for the user's
//! messages, calendar, reminders and contacts. launchd starts it, so macOS counts the leave to it and not to the
//! server, whose agents would share it. What it answers is in `ide_mac_sources::desk`; here is what only a program of
//! its own needs.

#![cfg(target_os = "macos")]

pub mod apple;
pub mod link;
pub mod window;

/// What the program reads below the home folder in its hull.
pub const READS: &[&str] = &[
    "Library/Messages",
    "Library/Group Containers/group.net.whatsapp.WhatsApp.shared",
    // Apple's interfaces read these inside the program that calls them.
    "Library/Application Support/AddressBook",
    "Library/Calendars",
    "Library/Group Containers/group.com.apple.calendar",
    "Library/Keychains",
];
