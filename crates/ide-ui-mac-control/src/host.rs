//! The app as the page reaches it (E99).

use ide_core::explain::Explained;
use ide_mac_control::settings::{Call, MacControl};
use ide_ui_settings::Setup;

/// Hears how the use of the Mac stands now, or why that is not known.
pub type Then = Box<dyn FnOnce(Result<MacControl, Explained>)>;

/// A page of System Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Background,
    Accessibility,
    ScreenRecording,
}

pub trait Host {
    /// Asks macOS off the main thread.
    fn setup(&self, then: Box<dyn FnOnce(Setup)>);
    /// Lets macOS start the program when it is asked, or no longer, off the main thread.
    fn set_up(&self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>);
    /// Why this Mac's server knows nothing of it; none where it does or is not reached.
    fn refuses(&self) -> Option<String>;
    /// Asks the server `call` off the main thread.
    fn ask(&self, call: Call, then: Then);
    fn open_settings(&self, pane: Pane);
}

ide_ui_common::host_slot! {
    /// Makes `host` the app this crate belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first window opens";
}
