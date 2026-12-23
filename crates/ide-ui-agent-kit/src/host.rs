//! The app as the kit reaches it: the kit's state, which the app keeps beside the agent tabs', and their timelines.

use std::rc::Rc;

/// What the kit needs of the app: its state, and the timelines that show the figures.
pub trait Host {
    fn state(&self) -> Rc<crate::state::State>;
    /// More of the figures the answers asked for are drawn: `changed`, which the timelines build their cards anew for.
    fn figures_arrived(&self, changed: &[splat_render::js::Key]);
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the kit belongs to; once, before the first agent tab opens.
    pub fn install(Host);
    /// The app the kit belongs to.
    pub fn host() expects "the agent tabs install the kit's host before the first agent tab";
}
