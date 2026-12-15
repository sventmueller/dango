#![no_main]

use ide_companion::{Grant, from_json, grant_record, granted_fingerprint, to_json};
use libfuzzer_sys::fuzz_target;

// A grant record's field and name as the iPhone reads them: a grant written again reads back as itself, and a record
// name gives back the fingerprint it was made from.
fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Some(grant) = from_json::<Grant>(&text) {
        assert_eq!(from_json::<Grant>(&to_json(&grant)).as_ref(), Some(&grant));
    }
    if let Some(fingerprint) = granted_fingerprint(&text) {
        assert!(!fingerprint.is_empty());
        assert_eq!(grant_record(fingerprint), text);
    }
    assert_eq!(
        granted_fingerprint(&grant_record(&text)),
        (!text.is_empty()).then_some(&*text)
    );
});
