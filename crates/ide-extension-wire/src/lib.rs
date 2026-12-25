//! What the app and the service that runs extensions say to each other (E548): the messages, the frames they travel in
//! and their limits, and the hand-over of the socket through XPC.
//!
//! Neither side trusts the other's bytes. A frame says how long it is before anything is reserved for it, and one that
//! is too long, cut off or not understood is an error, after which the reader closes the connection.
//!
//! ```
//! use ide_extension_wire::{Frame, ToService, VERSION};
//!
//! let mut bytes = Vec::new();
//! Frame::new(ToService::Hello { version: VERSION }).write(&mut bytes)?;
//! let read = Frame::<ToService>::read(&mut bytes.as_slice())?.unwrap();
//! assert_eq!(read.head, ToService::Hello { version: VERSION });
//! # Ok::<(), ide_extension_wire::WireError>(())
//! ```

#![deny(unsafe_code)]

mod files;
mod frame;
mod host;
pub mod limits;
mod message;
mod spans;
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "calls libxpc")]
pub mod xpc;

pub use files::{FileAnswer, FileCall, FileError, FileKind, Listed, Stat};
pub use frame::{Frame, WireError};
pub use host::{
    Archive, Command, HostAnswer, HostCall, HttpMethod, Redirects, Release, ReleaseAsset, SettingsPlace, Status,
};
pub use message::{
    ApiVersion, Call, Completion, CompletionLabel, Done, Edit, Embedded, Failure, LabelPart, Operation, ToApp,
    ToService, Worktree,
};
pub use spans::Span;

/// The version of these messages. The app and the service come from one bundle, so both sides want the same one; a
/// mismatch, as after an update under a running app, ends the connection.
pub const VERSION: u32 = 1;
