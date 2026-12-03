//! The activity view: a popover that lists what runs, each entry with Stop and a way to its tab, opened from the
//! toolbar with everything or from an agent tab with its session's work.

mod host;
pub mod model;
mod popover;

pub use host::{Host, State, install};
#[cfg(feature = "selftest")]
pub use popover::selftest_probe::{close, content, inspect, lines, press, updated_in_place, view};
pub use popover::{changed, list_changed, show_list, toggle, toolbar_item, workspace_closed};
