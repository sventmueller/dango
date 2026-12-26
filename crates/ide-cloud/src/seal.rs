//! The encrypted twins of [`Value::Private`] fields: writing to and reading from `CKRecord.encryptedValues`, and
//! writing plainly for an hour after the container refused a twin, as one does whose production schema lacks it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_cloud_kit::{CKRecord, CKRecordValue};
use objc2_foundation::NSString;

use crate::SEALED;
use crate::keyed::{encrypted, get, put};

/// How long writes go plain after the container refused an encrypted twin.
const PLAIN_FOR: Duration = Duration::from_secs(60 * 60);

/// `CKErrorInvalidArguments` and `CKErrorServerRejectedRequest`, as a field the schema lacks is refused.
pub(crate) const REFUSED: [isize; 2] = [12, 15];

/// Whether encrypted twins may be written now.
#[derive(Debug, Default)]
pub(crate) struct Sealing {
    /// Until when writes go plain, in milliseconds since 1970.
    plain_until: AtomicU64,
    /// The twins the container is known to take, by record type and field.
    known: Mutex<HashSet<(String, String)>>,
}

impl Sealing {
    pub(crate) fn allowed(&self) -> bool {
        now_ms() >= self.plain_until.load(Ordering::Relaxed)
    }

    /// The container took or handed out the twin of `field` of a record of type `kind`, so its schema has it.
    pub(crate) fn proven(&self, kind: &str, field: &str) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.insert((kind.to_owned(), field.to_owned()));
    }

    /// Whether the schema has the twin of `field` of a record of type `kind` for sure.
    pub(crate) fn is_proven(&self, kind: &str, field: &str) -> bool {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.contains(&(kind.to_owned(), field.to_owned()))
    }

    /// The container refused a twin: writes go plain for a while.
    pub(crate) fn refused(&self) {
        let until = now_ms().saturating_add(u64::try_from(PLAIN_FOR.as_millis()).unwrap_or(u64::MAX));
        self.plain_until.store(until, Ordering::Relaxed);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The key of `key`'s encrypted twin.
pub(crate) fn twin(key: &str) -> String {
    format!("{key}{SEALED}")
}

/// `keys` with the twin of each, for the keys a fetch asks for; a twin no record has matches nothing.
pub(crate) fn with_twins(keys: &[String]) -> Vec<String> {
    keys.iter().flat_map(|key| [key.clone(), twin(key)]).collect()
}

/// Where a private field's text goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Twin {
    /// Into the encrypted twin, clearing the plain field.
    Sealed,
    /// Into the plain field, clearing a twin written before.
    Plain,
    /// Into the plain field alone, as the container takes no twins.
    Refused,
}

impl Twin {
    /// Where a field that is `sealed` goes while twins are `allowed`.
    pub(crate) fn of(sealed: bool, allowed: bool) -> Twin {
        match (sealed, allowed) {
            (_, false) => Twin::Refused,
            (true, true) => Twin::Sealed,
            (false, true) => Twin::Plain,
        }
    }
}

/// Writes `text` into `record` as the field `key`, where `twin` says.
pub(crate) fn set_private(record: &CKRecord, key: &str, text: &str, twin: Twin) {
    let (plain, twin_key) = (NSString::from_str(key), NSString::from_str(&self::twin(key)));
    let text = NSString::from_str(text);
    let text: &ProtocolObject<dyn CKRecordValue> = ProtocolObject::from_ref(&*text);
    let encrypted = encrypted(record);
    if twin == Twin::Sealed {
        put(&*encrypted, &twin_key, Some(text));
        put(record, &plain, None);
    } else {
        put(record, &plain, Some(text));
        if twin == Twin::Plain {
            put(&*encrypted, &twin_key, None);
        }
    }
}

/// The text of `key`'s encrypted twin in `record`, if it holds one.
pub(crate) fn sealed_text(record: &CKRecord, key: &str) -> Option<String> {
    let object = get(&*encrypted(record), &NSString::from_str(&twin(key)))?;
    let object: &AnyObject = object.as_ref();
    object.downcast_ref::<NSString>().map(NSString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_asked_for_with_its_twin() {
        assert_eq!(
            with_twins(&["thread".to_owned()]),
            vec!["thread".to_owned(), "threadSealed".to_owned()]
        );
    }

    #[test]
    fn a_refused_twin_makes_writes_plain_for_a_while() {
        let sealing = Sealing::default();
        assert!(sealing.allowed());
        sealing.refused();
        assert!(!sealing.allowed());
    }
}
