//! A host without the Mac's power management, such as a Linux server: it sleeps on its own terms and runs on mains.

/// Stands for the Mac's activity; holds nothing.
pub(crate) struct Activity;

impl Activity {
    pub(crate) fn begin(_reason: &str) -> Activity {
        Activity
    }
}

/// Never known.
pub(crate) fn on_battery() -> Option<bool> {
    None
}
