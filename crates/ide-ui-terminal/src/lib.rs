//! A terminal session's view (E5, E12): the layer-backed view that hands a session keys, mouse, pastes and drops and
//! shows notices above it, draws its screen through `ide-ui-terminal-render`, finds what a ⌘-click points at, turns Mac keys
//! into terminal keys and decides what it can without AppKit. Tabs, panes and the sidebar stay in the app, which a
//! view reaches through `Host`, naming its window by id; the AppKit shorthands of all UI crates are in `ide-ui-common`.
//!
//! The modules form layers without a cycle, each knowing only those below it:
//!
//! 1. Without a view: `keys`, `links`, `smart`, `git`, `pace`, `banner`, and in `held` the state each part keeps in a view.
//! 2. `view`: the view's class with that state in its ivars; `state`: what all views share.
//! 3. `host`: the app's side and the open views by id.
//! 4. The parts, such as `session`, `frame`, `input`, `mouse`, `field`, `blocks` and `find`: each is what its state in
//!    `held` does with the view.
//! 5. `api`, what the app calls, and `wired`, the view's subclass that hands AppKit's calls to the parts.

mod access;
mod api;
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
mod held;
mod host;
mod input;
pub mod keys;
mod link_policy;
pub mod links;
mod look;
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
mod state;
mod view;
mod view3d;
mod wired;

pub use api::Joined;
pub use held::field::toggle::Look as FieldLook;
pub use host::{
    Change, ContextItem, EventsHost, FileProblem, Finished, Host, MenuHost, Opened, PortHolder, PortsHost, Relay,
    SessionsHost, SettingsHost, StateHost, SuggestHost, all_views, find, install, set_option_as_meta,
};
pub use input::chord_of;
pub use session::{lost_terminal, rejoins, release_session, spawn_options};
pub use state::State;
pub use view::TerminalView;
