//! Terminal sessions without a window: the user's shell in a PTY with its screen kept by `ide-vt` (E4), keys,
//! mouse and paste turned into bytes, shell integration for prompts and the working directory, the program in front
//! with coding agents recognised, and what pasting an image does.
//!
//! The view draws `Session::snapshot` and sends input through the session; events arrive on the session's reader
//! thread.

#![deny(unsafe_code)]

mod assets;
pub mod event;
mod fair;
pub mod fixes;
pub mod foreground;
pub mod frames;
pub use ide_vt::glyph;
/// The images and loaders of the graphics protocols (E27).
pub use ide_vt::graphics;
pub use ide_vt::model;
pub use ide_vt::search::Options as FindOptions;
pub use ide_vt::term::ratty;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod gather;
pub mod input;
pub mod integration;
mod io;
mod loads;
mod own;
pub mod paste;
pub mod problems;
#[expect(unsafe_code, reason = "opening the PTY and starting the program in it")]
mod pty;
pub mod session;
pub mod snapshot;
#[cfg_attr(target_vendor = "apple", expect(unsafe_code, reason = "the sysctl calls of macOS"))]
mod sys;
mod tap;

pub use event::{Clipboard, Event, Mark, ShellReport, WorkingDirectory};
pub use foreground::{Agent, Foreground};
pub use frames::{FrameSink, FrameSource};
pub use input::{InputModes, Key, KeyAction, KeyCode, Modifiers, MouseAction, MouseButton, MouseEvent, NamedKey};
pub use paste::{PasteAction, Refusal};
pub use session::{CellSide, Found, LockTimes, Options, Program, Scroll, SelectionKind, Session, Size, TypedLine};
pub use snapshot::{Cell, CellFlags, Cursor, CursorShape, Damage, Highlight, Palette, Point, Rgb, Snapshot};
pub use tap::{Front, Relayed, Tap};
