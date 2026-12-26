//! The activity view: a popover that lists what runs, each entry with Stop and a way to its tab, opened from the
//! toolbar with everything or from an agent tab with its session's work.

mod activity;
mod host;
pub mod model;
mod popover;
#[cfg(feature = "selftest")]
pub mod probe;

pub use activity::State;
pub use host::{Host, install};
pub use popover::{changed, list_changed, show_list, toggle, toolbar_item, workspace_closed};
#[cfg(feature = "selftest")]
pub use probe::{lines, press, updated_in_place, view};
