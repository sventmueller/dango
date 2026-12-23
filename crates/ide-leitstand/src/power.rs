//! Keeping the Mac awake while orders run (E169, A18), and the Mac's sleep, wake and battery as inputs (E168): one
//! `NSProcessInfo` activity with `NSActivityUserInitiated`, which also keeps App Nap off, held while any folder's
//! factory asks for it; the Mac's sleep and wake as the app's host tells them; and the power source, read with each
//! tick. Self-tests hold no activity (R12). Outside macOS, as in the Linux server, nothing is held and no battery read.

use std::any::Any;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[cfg(target_vendor = "apple")]
pub(super) use self::mac::{Activity, on_battery};
#[cfg(not(target_vendor = "apple"))]
pub(super) use self::other::{Activity, on_battery};

#[cfg(target_vendor = "apple")]
mod mac;
#[cfg(not(target_vendor = "apple"))]
mod other;

/// What keeps the Mac awake and tells of its sleep.
#[derive(Default)]
pub(super) struct Power {
    pub(super) activity: Option<Activity>,
    /// How many orders run in each folder whose factory holds the wake lock.
    pub(super) holders: BTreeMap<PathBuf, usize>,
    /// What keeps the host telling of the Mac's sleep and wake.
    pub(super) sleep: Option<Box<dyn Any>>,
    pub(super) battery: Option<bool>,
}

impl Drop for Power {
    fn drop(&mut self) {
        self.sleep = None;
        self.activity = None;
    }
}

#[cfg(feature = "selftest")]
impl Power {
    /// Whether a factory holds the wake lock now, which a self-test reads without the activity behind it.
    pub(super) fn requested(&self) -> bool {
        !self.holders.is_empty()
    }

    /// Whether the activity that keeps the Mac awake is held.
    pub(super) fn holds(&self) -> bool {
        self.activity.is_some()
    }
}
