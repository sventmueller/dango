//! The Software Factory as the app reaches it (E520): a [`Backend`] is the factory of one folder, [`Local`] over the
//! runtime in the app or [`Server`] over the connection to the server that runs its orders (E289, E305). The app
//! chooses one per folder; views and app speak only to that. Everything but the servers' lanes runs on the main thread.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod backend;
mod calls;
mod host;
mod kept;
mod lane;
mod link;
mod local;
mod server;
pub mod template_file;
#[cfg(test)]
mod testing;
mod unsaved;
pub mod workflow_file;

pub use backend::{Backend, Commands, Drafts, FolderNotices, Lifecycle, OrderTab, Orders, Sessions, SetupSteps, Then};
pub use calls::{tell_on, unanswered};
pub use host::{Back, Calls, Host, Return, Route};
pub use link::{asked, incoming, moved, new_id, outgoing};
pub use local::Local;
pub use server::Server;

/// The lane of the app's own server, beside those of the machines' slots.
pub const OWN: u64 = u64::MAX;
