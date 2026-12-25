//! The crate's one surface for the app's self-test: what it reads of the language servers' marks, menus and panels as
//! plain data, and what it does with them through the code the commands run. The hooks behind it live in each file's
//! `selftest_probe` module.

pub use crate::selftest_probe::*;
pub use crate::status::selftest_probe::note_of as status_note;

/// The status bar's entry and the crumbs above an editor.
pub mod status {
    pub use crate::status::selftest_probe::{crumbs, shown, text_points};
}
