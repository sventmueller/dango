//! What the records the app reads from CloudKit say.

use ide_cloud::{CloudError, Fields, Value};
use ide_companion::{
    DETAIL_AT, DETAIL_FIELD, Detail, FIELD, GRANT_FIELD, Snapshot, THREAD_FIELD, ThreadRead, from_json,
};

/// The servers' grants and the iPhones' keys of a query for them, as each record's name and text, which counts only
/// from the encrypted field; none before the first record, until which the schema lacks the record type.
pub(crate) fn grants(found: Result<Vec<(String, Fields)>, CloudError>) -> Result<Vec<(String, String)>, CloudError> {
    let records = match found {
        Err(why) if why.is_unknown_item() => Vec::new(),
        found => found?,
    };
    let sealed = records.into_iter().filter_map(|(name, fields)| {
        fields.into_iter().find_map(|(key, value)| match value {
            Value::Private { text, sealed: true } if key == GRANT_FIELD => Some((name.clone(), text)),
            _ => None,
        })
    });
    Ok(sealed.collect())
}

/// The snapshot a Mac's record holds.
pub(crate) fn snapshot(fields: &[(String, Value)]) -> Option<Snapshot> {
    text(fields, FIELD).and_then(Snapshot::from_json)
}

/// When the Mac wrote a live record, in milliseconds since 1970, and the lines in it.
pub(crate) fn live(fields: &[(String, Value)]) -> Option<(f64, Detail)> {
    let at = fields.iter().find_map(|(key, value)| match value {
        Value::Number(number) if key == DETAIL_AT => Some(*number),
        _ => None,
    });
    at.zip(text(fields, DETAIL_FIELD).and_then(from_json::<Detail>))
}

/// The read of a thread out of its records `tail` and `thread`, the latter asked for too when `whole`.
pub(crate) fn thread(records: &[(String, Fields)], tail: &str, thread: &str, whole: bool) -> ThreadRead {
    let of = |record: &str| {
        (records.iter())
            .find(|(name, _)| name == record)
            .and_then(|(_, fields)| text(fields, THREAD_FIELD))
            .map(str::to_owned)
    };
    ThreadRead {
        tail: of(tail),
        thread: of(thread),
        whole,
    }
}

fn text<'a>(fields: &'a [(String, Value)], key: &str) -> Option<&'a str> {
    fields.iter().find(|(name, _)| name == key)?.1.text()
}

#[cfg(test)]
mod tests {
    use ide_companion::{TextTail, to_json};

    use super::*;

    fn private(key: &str, text: &str, sealed: bool) -> (String, Value) {
        let text = text.to_owned();
        (key.to_owned(), Value::Private { text, sealed })
    }

    fn failed(code: isize, description: &str) -> CloudError {
        CloudError::CloudKit {
            code,
            description: description.to_owned(),
        }
    }

    #[test]
    fn a_schema_without_the_record_type_holds_no_grants_whatever_language_says_so() {
        assert_eq!(grants(Err(failed(11, "Eintragstyp nicht gefunden"))), Ok(Vec::new()));
        let unreadable = failed(12, "Field 'recordName' of this record type is not queryable");
        assert_eq!(
            grants(Err(unreadable.clone())),
            Err(unreadable),
            "the grants are unknown"
        );
    }

    #[test]
    fn a_grant_counts_only_from_the_encrypted_field() {
        let records = vec![
            ("grant-1".to_owned(), vec![private(GRANT_FIELD, "a", true)]),
            ("grant-2".to_owned(), vec![private(GRANT_FIELD, "b", false)]),
            (
                "grant-3".to_owned(),
                vec![(GRANT_FIELD.to_owned(), Value::Text("c".into()))],
            ),
        ];
        assert_eq!(grants(Ok(records)), Ok(vec![("grant-1".to_owned(), "a".to_owned())]));
    }

    #[test]
    fn a_live_record_needs_its_time_and_readable_lines() {
        let json = to_json(&Detail::Text(TextTail::default()));
        let at = (DETAIL_AT.to_owned(), Value::Number(5.0));
        let lines = private(DETAIL_FIELD, &json, true);
        assert!(live(&[at.clone(), lines.clone()]).is_some());
        assert!(live(&[lines]).is_none());
        assert!(live(&[at, private(DETAIL_FIELD, "{", false)]).is_none());
        assert!(live(&[]).is_none(), "there is no record");
    }

    #[test]
    fn a_threads_records_are_told_apart_by_their_names() {
        let records = vec![
            ("thread-s".to_owned(), vec![private(THREAD_FIELD, "whole", false)]),
            ("tail-s".to_owned(), vec![private(THREAD_FIELD, "tail", false)]),
        ];
        let read = thread(&records, "tail-s", "thread-s", true);
        assert_eq!(
            (read.tail.as_deref(), read.thread.as_deref()),
            (Some("tail"), Some("whole"))
        );
        let read = thread(&[], "tail-s", "thread-s", false);
        assert_eq!((read.tail, read.thread, read.whole), (None, None, false));
    }

    #[test]
    fn a_record_without_a_readable_snapshot_is_no_mac() {
        let json = to_json(&Snapshot::default());
        assert!(snapshot(&[private(FIELD, &json, false)]).is_some());
        assert!(snapshot(&[private(FIELD, "[]", false)]).is_none());
        assert!(snapshot(&[]).is_none());
    }
}
