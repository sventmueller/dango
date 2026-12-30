//! What the app shows of how agents use other apps of the user's Mac (docs/phase-45.md, E655–E662): the page of the
//! settings that sets their program up, says which rights are missing and what the user allowed, and shows the last
//! steps. What macOS and the server answer is the app's, which this crate reaches through its [`Host`].

mod host;
mod page;
#[cfg(feature = "selftest")]
pub mod probe;
mod words;

pub use host::{Host, Pane, Then, install};
pub use page::ControlPage;

/// The notification of [`changed`].
const CHANGED: &str = "ide.mac-control.changed";

/// Has the settings' page read again how the use of the Mac stands.
pub fn changed() {
    ide_ui_common::util::post(CHANGED);
}
