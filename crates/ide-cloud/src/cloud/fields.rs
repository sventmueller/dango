//! Field values between [`Value`] and a `CKRecord`.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_cloud_kit::{CKAsset, CKRecord, CKRecordID, CKRecordKeyValueSetting, CKRecordValue};
use objc2_foundation::{NSNumber, NSString, NSURL};

use crate::seal;
use crate::{Fields, SEALED, Value, copy_out};

pub(super) fn record_id(name: &str) -> Retained<CKRecordID> {
    // SAFETY: the name is a valid NSString; the id is freshly allocated.
    unsafe { CKRecordID::initWithRecordName(CKRecordID::alloc(), &NSString::from_str(name)) }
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
        seal::set_private(record, key, text, *sealed, allowed);
        return;
    }
    let key = NSString::from_str(key);
    match value {
        Value::Number(number) => {
            let number = NSNumber::new_f64(*number);
            // SAFETY: NSNumber is a record value and the record is not shared yet.
            unsafe { record.setObject_forKey(Some(ProtocolObject::from_ref(&*number)), &key) };
        }
        Value::Text(text) => {
            let text = NSString::from_str(text);
            // SAFETY: NSString is a record value and the record is not shared yet.
            unsafe { record.setObject_forKey(Some(ProtocolObject::from_ref(&*text)), &key) };
        }
        Value::Asset(path) => {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            // SAFETY: the URL is a valid file URL; the asset is freshly allocated.
            let asset = unsafe { CKAsset::initWithFileURL(CKAsset::alloc(), &url) };
            // SAFETY: CKAsset is a record value and the record is not shared yet.
            unsafe { record.setObject_forKey(Some(ProtocolObject::from_ref(&*asset)), &key) };
        }
        Value::Private { .. } => {}
    }
}

/// The fields `keys` of `record`, all when `keys` is empty; a field whose encrypted twin holds a text is that text as
/// a sealed [`Value::Private`].
pub(super) fn fields_of(record: &CKRecord, keys: &[String]) -> Fields {
    let keys: Vec<String> = if keys.is_empty() {
        // SAFETY: the record is CloudKit's answer and only read here; encrypted fields are listed apart.
        let (plain, encrypted) = unsafe { (record.allKeys(), record.encryptedValues().allKeys()) };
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
            // SAFETY: the record is only read here.
            let object = unsafe { record.objectForKey(&NSString::from_str(&key)) }?;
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
    // SAFETY: the asset is CloudKit's answer and only read here.
    let cached = unsafe { asset.fileURL() }?.to_file_path()?;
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
    use super::*;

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
