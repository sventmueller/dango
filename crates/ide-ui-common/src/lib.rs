//! What every AppKit part of Dango and Tapa shares: building controls, menu items, alerts (`alert`) and Auto Layout
//! constraints, the pieces every view is built from (`build`), the warning about a setting that was not kept
//! (`unsaved`), the panels' outline views and their row items (`panel`, `file_outline`), the data sources of tables
//! and outlines (`source`), notifications (`notify`, I9), hops to the main thread and the way back to what lives there
//! (`back`), callbacks that contain a panic, the system log, one undoable step in a text view, sizes, fonts and colours with the contrast rules of agent accents (`style`, `colour`, `ui_size`, E66), the colours of the
//! system or the chosen theme by what they are for (`paint`, `theme`, E538) and what lies behind
//! them in a window (`ground`, E542), ids for open objects
//! (`registry`), and the workspace as the UI crates reach it (`workspace_host`); `workbench` is what only Dango's
//! folder windows add to it. What the main thread wants to know of the disk it asks through `disk` (E513), such as
//! which of the recent folders in a menu are still there (`recent`). What a view reads again and again on another thread
//! goes through `reading`, which drops answers for a source left meanwhile (E524). Updates that may wait while the user gives input
//! queue in `defer`, those who wait for a state of an object in `waiting`, and `unattended` says whether anyone answers questions.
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
pub mod appearance;
pub mod back;
pub mod build;
pub mod colour;
pub mod defer;
pub mod diag;
pub mod disk;
mod exported;
pub mod file_outline;
pub mod fonts;
pub mod ground;
mod interface_size;
pub mod list_bar;
pub mod notify;
mod observe;
pub mod paint;
pub mod panel;
mod panel_row;
pub mod previews;
pub use ide_core::reading;
pub mod recent;
pub mod registry;
pub mod scale;
pub mod source;
pub mod style;
pub mod text_view;
pub mod theme;
pub mod ui_size;
pub mod unattended;
pub mod unsaved;
pub mod util;
pub mod waiting;
pub mod workbench;
pub mod workspace_host;

mod host_slot;
#[doc(hidden)]
pub use host_slot::installed_host;
