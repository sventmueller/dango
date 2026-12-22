//! The workspaces on screen, in two forms. [`Sidebar`] is a window's sidebar of workspaces: each row a workspace with
//! its name, base folder and branch, a dot while its agents work or wait for the user, and the switches of its panels,
//! which take the list's place; a workspace's tabs are native window tabs, which the app keeps. [`panel`] is the
//! workspaces panel among a folder window's panels: the workspaces that share the window's place, a click shows one,
//! dragging orders them, the context menu renames, reveals, copies the path and removes. [`swap`] brings a
//! workspace's tab group back at the place of the one that shows and takes that off screen, which both do; [`reports`]
//! decides what a window makes of what its tabs report. Display only; no AI integration.

mod cell;
pub use cell::mark_color;
mod footer;
pub use ide_ui_terminal::git;
pub mod browse;
pub mod model;
pub mod panel;
mod panel_view;
#[cfg(feature = "selftest")]
pub mod probe;
mod rename;
mod reorder;
pub mod reports;
mod row_view;
pub mod swap;
mod table;
mod view;

pub use model::{Connection, Entry, Kind, Mark, Panel, Remote, Status, Workspace};
pub use view::{PanelView, RowAction, Sidebar};
