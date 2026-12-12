//! The private CloudKit database of one container, as both the Mac app and the iPhone companion use it: the account's
//! state, records saved, fetched and deleted by name in the default zone, every record of a type, a query subscription
//! that pushes when records of a type are created or changed, and the record such a push is about. The caller names the
//! container, so this crate knows no product. Files travel as assets: a saved one is read from its path, a read one is
//! copied to a temporary file the caller deletes. Every request goes with a [`Priority`]: a few at a time, each priority
//! paced by its own budget and commands always ahead of bulk work, with [`Stats`] counting what went out. After CloudKit
//! asked to wait (`CKErrorRetryAfterKey`) or the network was gone, the next requests wait that long and then go out
//! staggered by priority.
//!
//! Every `done` closure runs once, on one of CloudKit's background queues.
//!
//! Off Apple platforms only the neutral parts build: [`Priority`], [`Value`], [`gate`] and [`schedule`], which the
//! CloudKit Web Services client of a Linux server (`ide-cloud-web`) paces its requests with (E298).

#[cfg(target_vendor = "apple")]
mod cloud;
#[cfg(target_vendor = "apple")]
mod seal;

pub mod gate;
mod instance;
pub mod schedule;
pub use instance::InstanceSlot;

#[cfg(target_vendor = "apple")]
pub use cloud::{Cloud, DatedRecord, Push, fields_of_push, record_of_push};

/// How urgently a request goes to CloudKit; the requests of a higher priority go first and lower ones never hold them up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    /// Commands, receipts, answers, notifications and signs of life.
    Control,
    /// A device's published state.
    State,
    /// What a user looks at now.
    Watched,
    /// Catching up and cleaning up.
    Bulk,
}

impl Priority {
    /// Every priority, the most urgent first.
    pub const ALL: [Priority; 4] = [Priority::Control, Priority::State, Priority::Watched, Priority::Bulk];
}

/// What the requests of one [`Priority`] did since the database was opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// Requests that went out, each page of a query counted apart.
    pub operations: u64,
    /// Records saved.
    pub saved: u64,
    /// Records fetched or found by a query.
    pub fetched: u64,
    /// Bytes of the text fields and asset files saved.
    pub bytes_saved: u64,
    /// Milliseconds requests waited before they went out.
    pub waited_ms: u64,
    /// Requests CloudKit refused as busy or over its rate.
    pub busy: u64,
}

/// What the requests of one database did, by [`Priority`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// [`Priority::Control`].
    pub control: Counts,
    /// [`Priority::State`].
    pub state: Counts,
    /// [`Priority::Watched`].
    pub watched: Counts,
    /// [`Priority::Bulk`].
    pub bulk: Counts,
}

impl Stats {
    /// The counts of `priority`.
    pub fn of(&self, priority: Priority) -> &Counts {
        match priority {
            Priority::Control => &self.control,
            Priority::State => &self.state,
            Priority::Watched => &self.watched,
            Priority::Bulk => &self.bulk,
        }
    }

    fn of_mut(&mut self, priority: Priority) -> &mut Counts {
        match priority {
            Priority::Control => &mut self.control,
            Priority::State => &mut self.state,
            Priority::Watched => &mut self.watched,
            Priority::Bulk => &mut self.bulk,
        }
    }
}

/// A field's value as the records of this crate hold it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A number, stored as a double.
    Number(f64),
    /// A text.
    Text(String),
    /// A file: saved from this path, read as a copy in the temporary folder that the caller deletes once done.
    Asset(std::path::PathBuf),
    /// A text with an encrypted twin `<key>Sealed` (`CKRecord.encryptedValues`): written there when `sealed`, while the
    /// schema allows it, else under the key itself; read from the twin when that holds a value, with `sealed` set.
    Private {
        /// The text.
        text: String,
        /// It goes, or came, through the encrypted twin.
        sealed: bool,
    },
}

/// What the key of a [`Value::Private`] field's encrypted twin adds to the key.
pub const SEALED: &str = "Sealed";

impl Value {
    /// The text of a [`Value::Text`] or [`Value::Private`].
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) | Value::Private { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Whether the value came through an encrypted twin.
    pub fn is_sealed(&self) -> bool {
        matches!(self, Value::Private { sealed: true, .. })
    }
}

/// A record's fields by key.
pub type Fields = Vec<(String, Value)>;

/// A record to save: its type, its name and the fields to write.
pub type Record<'a> = (&'a str, &'a str, &'a [(&'a str, Value)]);

/// The state of the iCloud account on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    /// Signed in, CloudKit can be used.
    Available,
    /// No iCloud account is signed in.
    NoAccount,
    /// Parental controls or a device management profile deny access.
    Restricted,
    /// CloudKit could not determine the state.
    Unknown,
    /// Signed in but not usable for now, for instance until the user confirms their password.
    TemporarilyUnavailable,
}

impl Account {
    /// The account for a `CKAccountStatus` value.
    #[cfg(any(test, target_vendor = "apple"))]
    fn from_status(status: isize) -> Account {
        match status {
            1 => Account::Available,
            2 => Account::Restricted,
            3 => Account::NoAccount,
            4 => Account::TemporarilyUnavailable,
            _ => Account::Unknown,
        }
    }
}

/// `CKErrorUnknownItem`: the record does not exist.
#[cfg(any(test, target_vendor = "apple"))]
const UNKNOWN_ITEM: isize = 11;
/// CloudKit's error code for a request of several records of which some failed; each says why in its own error.
#[cfg(target_vendor = "apple")]
const PARTIAL_FAILURE: isize = 2;

/// An error's text as the `done` closures receive it.
#[cfg(any(test, target_vendor = "apple"))]
fn describe(text: &str, code: isize) -> String {
    format!("{text} (code {code})")
}

/// The bytes of an asset read as [`Value::Asset`], deleting its copy.
pub fn take_asset(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let data = std::fs::read(path)?;
    std::fs::remove_file(path)?;
    Ok(data)
}

/// Copies the file of an asset CloudKit read out of its cache, which CloudKit empties once the callback returned.
#[cfg(any(test, target_vendor = "apple"))]
fn copy_out(cached: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COPIES: AtomicU64 = AtomicU64::new(0);
    let extension = cached
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let name = format!(
        "ckasset-{}-{}{extension}",
        std::process::id(),
        COPIES.fetch_add(1, Ordering::Relaxed)
    );
    let copy = std::env::temp_dir().join(name);
    std::fs::copy(cached, &copy)?;
    Ok(copy)
}

/// A closure that may be called once from a block CloudKit calls as `Fn`.
#[cfg(any(test, target_vendor = "apple"))]
struct Once<F>(std::sync::Mutex<Option<F>>);

#[cfg(any(test, target_vendor = "apple"))]
impl<F> Once<F> {
    fn new(f: F) -> Self {
        Once(std::sync::Mutex::new(Some(f)))
    }

    /// The closure the first time, `None` after.
    fn take(&self) -> Option<F> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map_to_accounts() {
        assert_eq!(Account::from_status(0), Account::Unknown);
        assert_eq!(Account::from_status(1), Account::Available);
        assert_eq!(Account::from_status(2), Account::Restricted);
        assert_eq!(Account::from_status(3), Account::NoAccount);
        assert_eq!(Account::from_status(4), Account::TemporarilyUnavailable);
        assert_eq!(Account::from_status(99), Account::Unknown);
    }

    #[test]
    fn errors_carry_their_code() {
        assert_eq!(describe("Record not found", UNKNOWN_ITEM), "Record not found (code 11)");
    }

    #[test]
    fn assets_are_copied_out_under_names_of_their_own() {
        let cached = std::env::temp_dir().join(format!("ide-cloud-test-{}.jpg", std::process::id()));
        std::fs::write(&cached, b"jpeg").expect("writes");
        let first = copy_out(&cached).expect("copies");
        let second = copy_out(&cached).expect("copies");
        assert_ne!(first, second);
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(take_asset(&first).expect("reads"), b"jpeg");
        assert!(!first.exists());
        for file in [cached, second] {
            std::fs::remove_file(file).expect("removes");
        }
    }

    #[test]
    fn once_hands_the_closure_out_once() {
        let once = Once::new(|| 7);
        assert_eq!(once.take().map(|f| f()), Some(7));
        assert!(once.take().is_none());
    }
}
