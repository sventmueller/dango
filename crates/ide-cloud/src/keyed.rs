//! Single fields of a `CKRecord` and of its encrypted values, by their key.

use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_cloud_kit::{CKRecord, CKRecordKeyValueSetting, CKRecordValue};
use objc2_foundation::NSString;

/// The encrypted values of `record`, which take the same fields as the record itself.
pub(crate) fn encrypted(record: &CKRecord) -> Retained<ProtocolObject<dyn CKRecordKeyValueSetting>> {
    record.encryptedValues()
}

/// The field `key` of a record or of its encrypted values.
pub(crate) fn get(
    fields: &(impl CKRecordKeyValueSetting + Message),
    key: &NSString,
) -> Option<Retained<ProtocolObject<dyn CKRecordValue>>> {
    fields.objectForKey(key)
}

/// Sets the field `key` of a record or of its encrypted values to `value`, removing it for `None`.
pub(crate) fn put(
    fields: &(impl CKRecordKeyValueSetting + Message),
    key: &NSString,
    value: Option<&ProtocolObject<dyn CKRecordValue>>,
) {
    fields.setObject_forKey(value, key)
}
