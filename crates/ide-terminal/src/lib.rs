//! Terminal sessions without a window: the user's shell in a PTY with its screen kept by `ide-vt` (E4), keys,
//! mouse and paste turned into bytes, shell integration for prompts and the working directory, the program in front
//! with coding agents recognised, and what pasting an image does.
//!
//! The view draws `Session::snapshot` and sends input through the session; events arrive on the session's reader
//! thread.

#![deny(unsafe_code)]

mod assets;
pub mod event;
pub mod fixes;
pub mod foreground;
pub mod frames;
mod screen_lock;
pub use ide_vt::cell::is_zero_width;
pub use ide_vt::glyph;
/// The images and loaders of the graphics protocols.
pub use ide_vt::graphics;
pub use ide_vt::model;
pub use ide_vt::search::Options as FindOptions;
pub use ide_vt::term::ratty;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod gather;
pub use ide_keys as input;
pub mod integration;
mod io;
mod loads;
mod options;
pub mod paste;
pub mod problems;
#[expect(unsafe_code, reason = "opening the PTY and starting the program in it")]
mod pty;
mod screen;
pub mod session;
mod shared;
mod shown;
pub mod snapshot;
mod styled;
mod sys;
mod tap;

pub use event::{Clipboard, Event, Mark, ShellReport, WorkingDirectory};
pub use foreground::{Agent, Foreground};
pub use frames::FrameSink;
pub use input::{InputModes, Key, KeyAction, KeyCode, Modifiers, MouseAction, MouseButton, MouseEvent, NamedKey};
pub use options::{Options, Program, Size};
pub use paste::{PasteAction, Refusal};
pub use session::{LockTimes, Session};
pub use shared::FrameSource;
pub use shown::{CellSide, Found, Scroll, SelectionKind, TypedLine};
pub use snapshot::{Cell, CellFlags, Cursor, CursorShape, Highlight, Palette, Point, Rgb, SharedRow, Snapshot};
pub use tap::{Front, Relayed, Tap};
