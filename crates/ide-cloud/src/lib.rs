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
//! Off Apple platforms only the neutral parts build: [`Priority`], [`Value`], [`gate`] and [`schedule`], which a Linux
//! server's `ide-server` compiles with.

#[cfg(target_vendor = "apple")]
mod cloud;
#[cfg(target_vendor = "apple")]
mod keyed;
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
    pub control: Counts,
    pub state: Counts,
    pub watched: Counts,
    pub bulk: Counts,
}

impl Stats {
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
    Text(String),
    /// A file: saved from this path, read as a copy in the temporary folder that the caller deletes once done.
    Asset(std::path::PathBuf),
    /// A text with an encrypted twin `<key>Sealed` (`CKRecord.encryptedValues`): written there when `sealed`, while the
    /// schema allows it, else under the key itself; read from the twin when that holds a value, with `sealed` set.
    Private {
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

/// `CKErrorUnknownItem`: the record does not exist, or the type a query asks for.
const UNKNOWN_ITEM: isize = 11;
/// CloudKit's error code for a request of several records of which some failed; each says why in its own error.
#[cfg(target_vendor = "apple")]
const PARTIAL_FAILURE: isize = 2;

/// Why a request to CloudKit failed, as the `done` closures receive it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudError {
    /// CloudKit's own error (`CKErrorDomain`), with its code and its description in the user's language.
    CloudKit { code: isize, description: String },
    /// CloudKit's own error that asks to wait `milliseconds` before the next request (`CKErrorRetryAfterKey`).
    RetryAfter {
        code: isize,
        description: String,
        milliseconds: u64,
    },
    /// An error of another domain on the way, such as the network's.
    Other {
        domain: String,
        code: isize,
        description: String,
    },
}

impl CloudError {
    /// The error's code in its domain.
    pub fn code(&self) -> isize {
        match self {
            CloudError::CloudKit { code, .. }
            | CloudError::RetryAfter { code, .. }
            | CloudError::Other { code, .. } => *code,
        }
    }

    /// The error's description in the user's language, as the system gave it.
    pub fn description(&self) -> &str {
        match self {
            CloudError::CloudKit { description, .. }
            | CloudError::RetryAfter { description, .. }
            | CloudError::Other { description, .. } => description,
        }
    }

    /// Whether CloudKit does not know what the request named: a record that does not exist, or in a query, which names
    /// no record, a record type the schema lacks until its first record.
    pub fn is_unknown_item(&self) -> bool {
        match self {
            CloudError::CloudKit { code, .. } | CloudError::RetryAfter { code, .. } => *code == UNKNOWN_ITEM,
            CloudError::Other { .. } => false,
        }
    }

    /// What the error means for the user.
    pub fn cause(&self) -> Cause {
        match self {
            CloudError::CloudKit { code, .. } => Cause::of(*code, None),
            CloudError::RetryAfter { code, milliseconds, .. } => Cause::of(*code, Some(*milliseconds as f64 / 1000.0)),
            CloudError::Other { domain, .. } if domain == "NSURLErrorDomain" => Cause::Offline,
            CloudError::Other { .. } => Cause::Other,
        }
    }
}

/// What a failed request means for the user, as far as CloudKit tells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cause {
    /// CloudKit limits the requests or is busy, and asks to wait this many seconds, if it says.
    Throttled {
        retry_after: Option<f64>,
    },
    /// The user's iCloud storage is full.
    QuotaFull,
    /// No iCloud account is signed in, or it cannot be used for now.
    NoAccount,
    /// There is no network.
    Offline,
    Other,
}

impl Cause {
    /// The cause of CloudKit error code `code` with the retry-after time `retry_after` in seconds.
    pub fn of(code: isize, retry_after: Option<f64>) -> Cause {
        match code {
            // CKErrorServiceUnavailable, CKErrorRequestRateLimited, CKErrorZoneBusy
            6 | 7 | 23 => Cause::Throttled { retry_after },
            // CKErrorQuotaExceeded
            25 => Cause::QuotaFull,
            // CKErrorNotAuthenticated, CKErrorAccountTemporarilyUnavailable
            9 | 36 => Cause::NoAccount,
            // CKErrorNetworkUnavailable, CKErrorNetworkFailure
            3 | 4 => Cause::Offline,
            _ if retry_after.is_some() => Cause::Throttled { retry_after },
            _ => Cause::Other,
        }
    }

    /// How much the cause tells the user, so the items of a partial failure name the one that matters most.
    pub fn weight(self) -> u8 {
        match self {
            Cause::NoAccount => 4,
            Cause::QuotaFull => 3,
            Cause::Throttled { .. } => 2,
            Cause::Offline => 1,
            Cause::Other => 0,
        }
    }
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (code {})", self.description(), self.code())
    }
}

impl std::error::Error for CloudError {}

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
    fn an_unknown_item_is_told_by_cloudkits_code_and_not_by_the_words() {
        let error = |code, description: &str| CloudError::CloudKit {
            code,
            description: description.into(),
        };
        assert!(error(UNKNOWN_ITEM, "Der Eintragstyp wurde nicht gefunden").is_unknown_item());
        assert!(!error(12, "Field is not queryable for this record type").is_unknown_item());
        let foreign = CloudError::Other {
            domain: "NSPOSIXErrorDomain".into(),
            code: UNKNOWN_ITEM,
            description: "Did not find record type: Grant".into(),
        };
        assert!(!foreign.is_unknown_item());
    }

    #[test]
    fn errors_carry_their_code() {
        let missing = CloudError::CloudKit {
            code: UNKNOWN_ITEM,
            description: "Record not found".into(),
        };
        assert_eq!(missing.to_string(), "Record not found (code 11)");
        let offline = CloudError::Other {
            domain: "NSURLErrorDomain".into(),
            code: -1009,
            description: "offline".into(),
        };
        assert_eq!(offline.to_string(), "offline (code -1009)");
        assert_eq!(offline.cause(), Cause::Offline);
        let waiting = CloudError::RetryAfter {
            code: 7,
            description: "busy".into(),
            milliseconds: 30_000,
        };
        assert_eq!(waiting.code(), 7);
        assert_eq!(
            waiting.cause(),
            Cause::Throttled {
                retry_after: Some(30.0)
            }
        );
    }

    #[test]
    fn codes_keep_what_they_mean_for_the_user() {
        assert_eq!(Cause::of(7, None), Cause::Throttled { retry_after: None });
        assert_eq!(Cause::of(15, Some(4.0)), Cause::Throttled { retry_after: Some(4.0) });
        assert_eq!(Cause::of(25, None), Cause::QuotaFull);
        assert_eq!(Cause::of(9, None), Cause::NoAccount);
        assert_eq!(Cause::of(36, None), Cause::NoAccount);
        assert_eq!(Cause::of(4, None), Cause::Offline);
        assert_eq!(Cause::of(UNKNOWN_ITEM, None), Cause::Other);
        assert!(Cause::NoAccount.weight() > Cause::QuotaFull.weight());
        assert!(Cause::QuotaFull.weight() > Cause::Throttled { retry_after: None }.weight());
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
