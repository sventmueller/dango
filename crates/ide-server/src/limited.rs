//! Work that nobody watches and that may read what strangers wrote (docs/phase-42.md, E615, E616).

pub(crate) mod agents;
pub(crate) mod exit;
pub(crate) mod files;
pub mod inside;
pub(crate) mod leftovers;
pub(crate) mod logins;
pub(crate) mod news;
pub(crate) mod offers;
pub(crate) mod order;
pub(crate) mod order_tools;
pub(crate) mod reader;
pub(crate) mod run;
pub(crate) mod services;
pub(crate) mod session;
pub(crate) mod toolbox;

pub use files::{COMMAND as FILES, serve as serve_files};
