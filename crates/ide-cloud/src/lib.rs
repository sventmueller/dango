//! The private CloudKit database of one container, as both the Mac app and the iPhone companion use it: the account's
//! state, records saved and fetched by name in the default zone, every record of a type, a query subscription that
//! pushes when records of a type are created or changed, and the record such a push is about. The caller names the
//! container, so this crate knows no product.
//!
//! Every `done` closure runs once, on one of CloudKit's background queues.

#[cfg(target_vendor = "apple")]
mod cloud;

#[cfg(target_vendor = "apple")]
pub use cloud::{Cloud, record_of_push};

/// A field's value as the records of this crate hold it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A number, stored as a double.
    Number(f64),
    /// A text.
    Text(String),
}

/// A record's fields by key.
pub type Fields = Vec<(String, Value)>;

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

/// An error's text as the `done` closures receive it.
#[cfg(any(test, target_vendor = "apple"))]
fn describe(text: &str, code: isize) -> String {
    format!("{text} (code {code})")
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
    fn once_hands_the_closure_out_once() {
        let once = Once::new(|| 7);
        assert_eq!(once.take().map(|f| f()), Some(7));
        assert!(once.take().is_none());
    }
}
