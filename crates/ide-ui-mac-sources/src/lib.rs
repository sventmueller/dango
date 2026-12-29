//! What the app shows of the Mac's sources (docs/phase-44.md, E640–E642): the page of the settings that sets their
//! program up and says which rights are missing, and the sheet over a reply that only the user sends. What macOS and
//! the server answer is the app's, which this crate reaches through its [`Host`].

mod host;
mod page;
#[cfg(feature = "selftest")]
pub mod probe;
mod sheet;
mod words;

pub use host::{Host, Pane, Setup, Then, install};
pub use page::SourcesPage;
pub use sheet::show_draft;

/// The notification of [`changed`].
const CHANGED: &str = "ide.mac-sources.changed";

/// Has the settings' page read again how the sources stand.
pub fn changed() {
    ide_ui_common::util::post(CHANGED);
}
