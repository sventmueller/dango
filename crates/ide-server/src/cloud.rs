//! The iPhone's side of the server, kept in `ide-server-cloud`; the server app on a Mac gives it its own CloudKit
//! container (stage 5), a Linux server keeps its workspaces here for the iPhone that reaches it directly (E304).

#[cfg(test)]
mod e2e;
#[cfg(test)]
mod hub_tests;

pub use ide_server_cloud::{Cadence, Error, Found, Save, Store, ci, shown_id};
pub(crate) use ide_server_cloud::{Host, bridge, companion, direct, prompt_lines};
#[cfg(test)]
pub(crate) use ide_server_cloud::{commands, images, open, run_once, snapshot, threads, view};
