//! The app as the page and the sheet reach it (E99).

use ide_core::explain::Explained;
use ide_mac_sources::draft::MessageDraft;
use ide_mac_sources::settings::{Call, MacSources};

/// Hears how the sources stand now, or why that is not known.
pub type Then = Box<dyn FnOnce(Result<MacSources, Explained>)>;

/// How the program that reads the sources stands to macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setup {
    /// This build has none in its bundle.
    Missing,
    Off,
    /// The user does not let it run in the background.
    NeedsApproval,
    On,
}

/// A page of System Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Background,
    Calendars,
    Reminders,
    Contacts,
    FullDiskAccess,
}

pub trait Host {
    /// Asks macOS off the main thread.
    fn setup(&self, then: Box<dyn FnOnce(Setup)>);
    /// Lets macOS start the program when it is asked, or no longer, off the main thread.
    fn set_up(&self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>);
    /// Why this Mac's server knows nothing of the sources; none where it does or is not reached.
    fn refuses(&self) -> Option<String>;
    /// Asks the server `call` off the main thread.
    fn ask(&self, call: Call, then: Then);
    fn open_settings(&self, pane: Pane);
    /// Opens `draft` with `text` in its app, where the user sends it or not.
    fn open_draft(&self, draft: &MessageDraft, text: &str) -> Result<(), Explained>;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app this crate belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first window opens";
}
