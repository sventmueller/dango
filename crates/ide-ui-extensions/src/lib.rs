//! Extensions and the look in both apps (docs/phase-37.md): the settings of theme, file icons and transparency with a
//! preview of them, which each app lays out among its own rows, the page that finds and installs extensions, and the
//! [`State`] with what is installed.

mod host;
pub mod listing;
mod look;
pub mod model;
mod page;
mod preview;
#[cfg(feature = "selftest")]
pub mod probe;
mod shop;
mod state;
pub mod words;

pub use host::{Decided, Host, Known, Row, Section, install};
pub use ide_extensions::{ExtensionId, Kind};
pub use look::LookSettings;
pub use page::{ExtensionsPage, ask_to_remove, offer};
pub use shop::{Shop, Stock, Stocked};
pub use state::{State, changed, on_change};
