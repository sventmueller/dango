//! The self-test's hooks of `markdown.rs`, kept out of its production code: what the self-test calls directly, without
//! menus, panels or the general pasteboard.

#[cfg(feature = "export")]
pub use crate::markdown::bar::selftest_probe::bar_export;
pub use crate::markdown::bar::selftest_probe::{bar_title, press_bar_button};
#[cfg(feature = "export")]
pub use crate::markdown::export::{Kind, Outcome, Source, start as export_to};
pub use crate::markdown::format::link_with;
pub use crate::markdown::paste::rich as paste_from;
#[cfg(feature = "export")]
pub use crate::markdown::source_of;
pub use crate::markdown::splat_app::saved_now as saved_for_splat;
pub use crate::markdown::{Command, perform, validate};
