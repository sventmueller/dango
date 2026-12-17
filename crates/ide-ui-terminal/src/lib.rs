//! A terminal session's view (E5, E12): the layer-backed view that hands a session keys, mouse, pastes and drops and
//! shows notices above it, draws its screen through `ide-ui-terminal-render`, finds what a ⌘-click points at, turns Mac keys
//! into terminal keys and decides what it can without AppKit. Tabs, panes and the sidebar stay in the app, which a
//! view reaches through `Host`, naming its window by id; the AppKit shorthands of all UI crates are in `ide-ui-common`.

mod access;
mod appearance;
mod banner;
mod blocks;
mod clip;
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
#[cfg(feature = "selftest")]
pub mod inspect;
pub mod keys;
mod link_policy;
pub mod links;
mod metal;
pub mod model;
mod mouse;
pub mod palette;
mod parts;
mod paste_guard;
mod scrollbar;
pub mod secure;
mod session;
mod smart;
mod view;
mod view3d;

pub use field::toggle::Look as FieldLook;
#[cfg(feature = "selftest")]
use host::latest_id;
pub use host::{
    Change, ContextItem, FileProblem, Finished, Host, Opened, PortHolder, Relay, State, all_views, find, install,
    set_option_as_meta,
};
use host::{forget, host, listener, next_id, option_as_meta, register};
pub use input::chord_of;
#[cfg(feature = "selftest")]
pub use mouse::link_target;
pub use session::{rejoins, release_session, spawn_options};
pub use view::{Joined, TerminalView};
