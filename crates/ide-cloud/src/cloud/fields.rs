//! Field values between [`Value`] and a `CKRecord`.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, Message};
use objc2_cloud_kit::{CKAsset, CKRecord, CKRecordID, CKRecordKeyValueSetting, CKRecordValue};
use objc2_foundation::{NSArray, NSNumber, NSString, NSURL};

use crate::seal;
use crate::{Fields, SEALED, Value, copy_out};

pub(super) fn record_id(name: &str) -> Retained<CKRecordID> {
    CKRecordID::initWithRecordName(CKRecordID::alloc(), &NSString::from_str(name))
}

/// The name of the record `id` identifies.
pub(super) fn name_of(id: &CKRecordID) -> String {
    id.recordName().to_string()
}

/// A new record of type `kind` named `name` in the default zone.
pub(super) fn new_record(kind: &str, name: &str) -> Retained<CKRecord> {
    CKRecord::initWithRecordType_recordID(CKRecord::alloc(), &NSString::from_str(kind), &record_id(name))
}

/// The server modification time of `record` in seconds since 1970, if known.
pub(super) fn modified(record: &CKRecord) -> Option<f64> {
    record.modificationDate().map(|date| date.timeIntervalSince1970())
}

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

/// The names of the fields set in a record or in its encrypted values.
fn keys_of(fields: &(impl CKRecordKeyValueSetting + Message)) -> Retained<NSArray<NSString>> {
    fields.allKeys()
}

/// The bytes `fields` put on the wire as [`crate::Counts::bytes_saved`] counts them: texts and asset files.
pub(super) fn saved_bytes(fields: &[(String, Value)]) -> u64 {
    fields
        .iter()
        .map(|(_, value)| match value {
            Value::Text(text) | Value::Private { text, .. } => u64::try_from(text.len()).unwrap_or(u64::MAX),
            Value::Asset(path) => std::fs::metadata(path).map_or(0, |meta| meta.len()),
            Value::Number(_) => 0,
        })
        .fold(0, u64::saturating_add)
}

pub(super) fn set(record: &CKRecord, key: &str, value: &Value, allowed: bool) {
    if let Value::Private { text, sealed } = value {
        seal::set_private(record, key, text, seal::Twin::of(*sealed, allowed));
        return;
    }
    let key = NSString::from_str(key);
    match value {
        Value::Number(number) => {
            let number = NSNumber::new_f64(*number);
            put(record, &key, Some(ProtocolObject::from_ref(&*number)));
        }
        Value::Text(text) => {
            let text = NSString::from_str(text);
            put(record, &key, Some(ProtocolObject::from_ref(&*text)));
        }
        Value::Asset(path) => {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            let asset = CKAsset::initWithFileURL(CKAsset::alloc(), &url);
            put(record, &key, Some(ProtocolObject::from_ref(&*asset)));
        }
        Value::Private { .. } => {}
    }
}

/// The fields `keys` of `record`, all when `keys` is empty; a field whose encrypted twin holds a text is that text as
/// a sealed [`Value::Private`].
pub(super) fn fields_of(record: &CKRecord, keys: &[String]) -> Fields {
    let keys: Vec<String> = if keys.is_empty() {
        // Encrypted fields are listed apart from the plain ones.
        let (plain, encrypted) = (keys_of(record), keys_of(&*encrypted(record)));
        let all: Vec<String> = plain
            .iter()
            .chain(encrypted.iter())
            .map(|key| key.to_string())
            .collect();
        let mut plain: Vec<String> = all
            .iter()
            .map(|key| key.strip_suffix(SEALED).unwrap_or(key).to_owned())
            .collect();
        plain.sort();
        plain.dedup();
        plain
    } else {
        keys.to_vec()
    };
    keys.into_iter()
        .filter_map(|key| {
            if let Some(text) = seal::sealed_text(record, &key) {
                return Some((key, Value::Private { text, sealed: true }));
            }
            let object = get(record, &NSString::from_str(&key))?;
            value_of(&object).map(|value| (key, value))
        })
        .collect()
}

fn value_of(object: &ProtocolObject<dyn CKRecordValue>) -> Option<Value> {
    let object: &AnyObject = object.as_ref();
    if let Some(text) = object.downcast_ref::<NSString>() {
        return Some(Value::Text(text.to_string()));
    }
    if let Some(number) = object.downcast_ref::<NSNumber>() {
        return Some(Value::Number(number.as_f64()));
    }
    let asset = object.downcast_ref::<CKAsset>()?;
    let cached = asset.fileURL()?.to_file_path()?;
    match copy_out(&cached) {
        Ok(copy) => Some(Value::Asset(copy)),
        Err(why) => {
            eprintln!("ide-cloud: asset {} not copied: {why}", cached.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2_foundation::NSDate;

    use super::*;
    use crate::cloud::tests::record;
    use crate::take_asset;

    fn private(text: &str, sealed: bool) -> Value {
        Value::Private {
            text: text.to_owned(),
            sealed,
        }
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn a_record_id_names_its_record() {
        assert_eq!(name_of(&record_id("n1")), "n1");
    }

    #[test]
    fn numbers_texts_and_assets_read_back_as_written() {
        let file = std::env::temp_dir().join(format!("ide-cloud-fields-{}.txt", std::process::id()));
        std::fs::write(&file, b"asset").expect("writes");
        let record = record(
            "n1",
            &[
                ("count", Value::Number(2.5)),
                ("title", Value::Text("hello".to_owned())),
                ("file", Value::Asset(file.clone())),
            ],
        );
        let fields = fields_of(&record, &keys(&["count", "title", "file", "absent"]));
        assert_eq!(fields.len(), 3, "a field the record lacks is left out");
        assert_eq!(fields[0], ("count".to_owned(), Value::Number(2.5)));
        assert_eq!(fields[1], ("title".to_owned(), Value::Text("hello".to_owned())));
        let Value::Asset(copy) = &fields[2].1 else {
            panic!("the file reads back as an asset");
        };
        assert_ne!(copy, &file, "the asset is read as a copy");
        assert_eq!(take_asset(copy).expect("reads the copy"), b"asset");
        std::fs::remove_file(file).expect("removes");
    }

    #[test]
    fn an_asset_whose_file_is_gone_is_left_out() {
        let file = std::env::temp_dir().join(format!("ide-cloud-gone-{}.txt", std::process::id()));
        std::fs::write(&file, b"asset").expect("writes");
        let record = record("n1", &[("file", Value::Asset(file.clone()))]);
        std::fs::remove_file(&file).expect("removes");
        assert!(fields_of(&record, &keys(&["file"])).is_empty());
    }

    #[test]
    fn fields_of_other_types_are_left_out() {
        let record = record("n1", &[]);
        let date = NSDate::now();
        put(
            &*record,
            &NSString::from_str("when"),
            Some(ProtocolObject::from_ref(&*date)),
        );
        assert!(fields_of(&record, &[]).is_empty());
    }

    #[test]
    fn a_sealed_text_goes_to_its_twin_and_reads_back_sealed() {
        let record = record(
            "n1",
            &[
                ("body", private("secret", true)),
                ("title", Value::Text("hi".to_owned())),
            ],
        );
        assert!(get(&*record, &NSString::from_str("body")).is_none());
        assert_eq!(
            fields_of(&record, &[]),
            vec![
                ("body".to_owned(), private("secret", true)),
                ("title".to_owned(), Value::Text("hi".to_owned()))
            ]
        );
    }

    #[test]
    fn a_private_text_goes_plainly_unless_sealed_and_allowed() {
        let unsealed = record("n1", &[("body", private("open", false))]);
        assert_eq!(
            fields_of(&unsealed, &[]),
            vec![("body".to_owned(), Value::Text("open".to_owned()))]
        );
        let refused = record("n2", &[]);
        set(&refused, "body", &private("plain", true), false);
        assert_eq!(
            fields_of(&refused, &keys(&["body"])),
            vec![("body".to_owned(), Value::Text("plain".to_owned()))]
        );
    }

    #[test]
    fn writing_plainly_clears_the_twin_written_before() {
        let record = record("n1", &[("body", private("old", true))]);
        set(&record, "body", &private("new", false), true);
        assert_eq!(
            fields_of(&record, &[]),
            vec![("body".to_owned(), Value::Text("new".to_owned()))]
        );
    }

    #[test]
    fn saved_bytes_count_texts_and_asset_files() {
        let asset = std::env::temp_dir().join(format!("ide-cloud-bytes-{}", std::process::id()));
        std::fs::write(&asset, [0u8; 10]).expect("writes");
        let fields = vec![
            ("title".to_owned(), Value::Text("hello".to_owned())),
            ("count".to_owned(), Value::Number(3.0)),
            (
                "body".to_owned(),
                Value::Private {
                    text: "abc".to_owned(),
                    sealed: true,
                },
            ),
            ("file".to_owned(), Value::Asset(asset.clone())),
        ];
        assert_eq!(saved_bytes(&fields), 18);
        std::fs::remove_file(asset).expect("removes");
    }
}
