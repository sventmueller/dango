//! What the small programs with rights of macOS's of their own share (docs/phase-44.md, E640; docs/phase-45.md, E655).
//! The server never has these rights, since every agent it starts would inherit them.

#[cfg(target_os = "macos")]
pub mod bundle;
#[cfg(target_os = "macos")]
pub mod caller;
#[cfg(target_os = "macos")]
pub mod hull;
#[cfg(target_os = "macos")]
pub mod link;
pub mod signed;
