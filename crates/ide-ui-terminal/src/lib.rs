//! A terminal session's view (E5, E12): the layer-backed view that hands a session keys, mouse, pastes and drops and
//! shows notices above it, draws its screen through `ide-ui-terminal-render`, finds what a ⌘-click points at, turns Mac keys
//! into terminal keys and decides what it can without AppKit. Tabs, panes and the sidebar stay in the app, which a
//! view reaches through `Host`, naming its window by id; the AppKit shorthands of all UI crates are in `ide-ui-common`.

mod access;
mod appearance;
mod banner;
mod bell;
mod blocks;
mod clip;
mod context_menu;
mod copy;
mod field;
mod find;
mod frame;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod git;
mod graphics;
mod grid;
mod host;
mod input;
pub mod keys;
mod link_policy;
pub mod links;
mod metal;
mod mouse;
mod notice;
mod pace;
pub mod palette;
mod pane;
mod paste_guard;
mod presence;
#[cfg(feature = "selftest")]
pub mod probe;
mod scrollbar;
pub mod secure;
mod session;
mod smart;
mod view;
mod view3d;

pub use field::toggle::Look as FieldLook;
pub use host::{
    Change, ContextItem, EventsHost, FileProblem, Finished, Host, MenuHost, Opened, PortHolder, PortsHost, Relay,
    SessionsHost, SettingsHost, State, StateHost, SuggestHost, all_views, find, install, set_option_as_meta,
};
use host::{forget, listener, next_id, option_as_meta, register};
pub use input::chord_of;
pub use session::{lost_terminal, rejoins, release_session, spawn_options};
pub use view::{Joined, TerminalView};
