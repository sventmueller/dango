//! The page "Konnektoren" of the settings (docs/phase-42.md): the services a server uses for its agents, how the user
//! connects them and what agents may do with each. The server keeps and uses them; this crate asks it through the app,
//! its [`Host`], and lends it the browser for a sign-in.

mod browser;
mod database;
pub mod found;
mod host;
mod mailbox;
mod models;
mod page;
#[cfg(feature = "selftest")]
pub mod probe;
mod words;

pub use host::{Answer, Host, Server, Then, install};
pub use page::ConnectorsPage;
