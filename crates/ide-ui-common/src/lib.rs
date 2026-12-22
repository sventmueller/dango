//! What every AppKit part of Dango and Tapa shares: building controls, menu items, alerts (`alert`) and Auto Layout
//! constraints, the panels' outline views and their row items (`panel`, `file_outline`), the data sources of tables and
//! outlines (`source`), notifications (`notify`, I9),
//! hops to the main thread, callbacks that contain a panic, the system log, one undoable step in a text view, sizes,
//! fonts and colours with the contrast rules of agent accents (`style`, `colour`, `ui_size`, E66), ids for open objects
//! (`registry`), and the workspace as the UI crates reach it (`workspace_host`); `workbench` is what only Dango's
//! folder windows add to it.
//!
//! A system callback that panics gives its fallback instead of unwinding into the system's frames:
//!
//! ```
//! use ide_ui_common::util::guarded;
//!
//! assert_eq!(guarded(0, || 7), 7);
//! assert_eq!(guarded(0, || -> i32 { panic!("a bug") }), 0);
//! ```

pub mod alert;
pub mod colour;
pub mod diag;
pub mod file_outline;
pub mod notify;
pub mod panel;
pub mod registry;
pub mod scale;
pub mod source;
pub mod style;
pub mod text_view;
pub mod ui_size;
pub mod util;
pub mod workbench;
pub mod workspace_host;

mod host_slot;
#[doc(hidden)]
pub use host_slot::installed_host;
