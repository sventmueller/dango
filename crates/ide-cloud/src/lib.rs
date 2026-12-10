//! The private CloudKit database of one container, as both the Mac app and the iPhone companion use it: the account's
//! state, records saved, fetched and deleted by name in the default zone, every record of a type, a query subscription
//! that pushes when records of a type are created or changed, and the record such a push is about. The caller names the
//! container, so this crate knows no product. Files travel as assets: a saved one is read from its path, a read one is
//! copied to a temporary file the caller deletes. After CloudKit asked to wait (`CKErrorRetryAfterKey`) or the network
//! was gone, the next requests wait that long before they go out.
//!
//! Every `done` closure runs once, on one of CloudKit's background queues.

#[cfg(target_vendor = "apple")]
mod cloud;

#[cfg(any(test, target_vendor = "apple"))]
mod gate;
mod instance;
pub use instance::InstanceSlot;

#[cfg(target_vendor = "apple")]
pub use cloud::{Cloud, DatedRecord, Push, fields_of_push, record_of_push};

/// A field's value as the records of this crate hold it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A number, stored as a double.
    Number(f64),
    /// A text.
    Text(String),
    /// A file: saved from this path, read as a copy in the temporary folder that the caller deletes once done.
    Asset(std::path::PathBuf),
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
