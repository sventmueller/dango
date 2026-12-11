//! The encrypted twins of [`Value::Private`] fields: writing to and reading from `CKRecord.encryptedValues`, and
//! writing plainly for an hour after the container refused a twin, as one does whose production schema lacks it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_cloud_kit::{CKRecord, CKRecordKeyValueSetting, CKRecordValue};
use objc2_foundation::NSString;

use crate::SEALED;

/// How long writes go plain after the container refused an encrypted twin.
const PLAIN_FOR: Duration = Duration::from_secs(60 * 60);

/// `CKErrorInvalidArguments` and `CKErrorServerRejectedRequest`, as a field the schema lacks is refused.
pub(crate) const REFUSED: [isize; 2] = [12, 15];

/// Whether encrypted twins may be written now.
#[derive(Debug, Default)]
pub(crate) struct Sealing {
    /// Until when writes go plain, in milliseconds since 1970.
    plain_until: AtomicU64,
}

impl Sealing {
    pub(crate) fn allowed(&self) -> bool {
        now_ms() >= self.plain_until.load(Ordering::Relaxed)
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

/// Writes `text` into `record` as the field `key`: into its twin when `sealed` and twins may be written, clearing the
/// plain field, else plainly, clearing a twin written before when twins may be written.
pub(crate) fn set_private(record: &CKRecord, key: &str, text: &str, sealed: bool, allowed: bool) {
    let (plain, twin) = (NSString::from_str(key), NSString::from_str(&twin(key)));
    let text = NSString::from_str(text);
    let text: &ProtocolObject<dyn CKRecordValue> = ProtocolObject::from_ref(&*text);
    // SAFETY: the record is not shared yet; NSString is a record value and nil removes a field.
    unsafe {
        let encrypted = record.encryptedValues();
        if sealed && allowed {
            encrypted.setObject_forKey(Some(text), &twin);
            record.setObject_forKey(None, &plain);
        } else {
            record.setObject_forKey(Some(text), &plain);
            if allowed {
                encrypted.setObject_forKey(None, &twin);
            }
        }
    }
}

/// The text of `key`'s encrypted twin in `record`, if it holds one.
pub(crate) fn sealed_text(record: &CKRecord, key: &str) -> Option<String> {
    // SAFETY: the record is CloudKit's answer and only read here.
    let object = unsafe { record.encryptedValues().objectForKey(&NSString::from_str(&twin(key))) }?;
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
