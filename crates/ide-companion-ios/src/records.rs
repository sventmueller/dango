//! What the records the app reads from CloudKit say.

use ide_cloud::{CloudError, DatedRecord, Fields, Value};
use ide_companion::{
    DETAIL_AT, DETAIL_FIELD, Detail, FIELD, GRANT_FIELD, Publication, Snapshot, Snapshots, THREAD_FIELD, ThreadRead,
    from_json,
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

/// The machines' snapshots a read of iCloud brought.
#[derive(Default)]
pub(crate) struct Published {
    pub(crate) read: Vec<Publication>,
    /// The records whose snapshot this version of the app cannot read, with when they were written.
    pub(crate) unreadable: Vec<(String, f64)>,
}

impl Published {
    pub(crate) fn of(records: Vec<DatedRecord>) -> Published {
        let mut published = Published::default();
        for record in records {
            match (record.modified, snapshot(&record.fields)) {
                (Some(modified), Some(snapshot)) => published.read.push(Publication {
                    record: record.name,
                    modified,
                    snapshot,
                }),
                (modified, _) => published.unreadable.push((record.name, modified.unwrap_or_default())),
            }
        }
        published
    }

    /// The snapshot of the one record read by its name: `Some(None)` when the record is gone, `None` when it is there
    /// but cannot be read.
    pub(crate) fn one(mut self) -> Option<Option<Publication>> {
        self.unreadable.is_empty().then(|| self.read.pop())
    }

    /// What the machines report that run at `now`, where `own` is the name of this app; `None` when some do and none of
    /// them can be read.
    pub(crate) fn active(&self, now: f64, own: &str) -> Option<Snapshots> {
        let read = self.read.iter().any(|machine| machine.is_active(now));
        let unreadable = (self.unreadable.iter()).any(|(_, modified)| Publication::fresh_at(*modified, now));
        (read || !unreadable).then(|| Snapshots::active(&self.read, now, own))
    }
}

/// The snapshot a Mac's record holds.
fn snapshot(fields: &[(String, Value)]) -> Option<Snapshot> {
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

    /// The record `name` with `json` as its snapshot, written at `modified`.
    fn machine(name: &str, json: &str, modified: f64) -> DatedRecord {
        DatedRecord {
            name: name.to_owned(),
            modified: Some(modified),
            fields: vec![private(FIELD, json, false)],
        }
    }

    #[test]
    fn a_record_whose_snapshot_cannot_be_read_is_not_taken_for_gone() {
        let json = to_json(&Snapshot::default());
        let one = |records| {
            Published::of(records)
                .one()
                .map(|found| found.map(|found| found.record))
        };
        assert_eq!(one(vec![machine("mac-a", &json, 5.0)]), Some(Some("mac-a".to_owned())));
        assert_eq!(one(Vec::new()), Some(None), "the record is gone");
        assert_eq!(one(vec![machine("mac-a", "[]", 5.0)]), None);
        let undated = DatedRecord {
            modified: None,
            ..machine("mac-a", &json, 5.0)
        };
        assert_eq!(one(vec![undated]), None);
    }

    #[test]
    fn machines_that_run_but_cannot_be_read_are_not_taken_for_none() {
        let json = to_json(&Snapshot::default());
        let active = |records, now| Published::of(records).active(now, "App").is_some();
        assert!(active(Vec::new(), 10.0));
        assert!(!active(vec![machine("mac-a", "[]", 5.0)], 10.0));
        assert!(active(vec![machine("mac-a", "[]", 5.0)], 1000.0), "it runs no more");
        assert!(active(
            vec![machine("mac-a", "[]", 5.0), machine("mac-b", &json, 5.0)],
            10.0
        ));
    }
}
