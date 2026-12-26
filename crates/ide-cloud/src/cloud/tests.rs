use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use objc2::DowncastTarget;
use objc2::runtime::AnyObject;
use objc2_cloud_kit::{
    CKErrorDomain, CKErrorRetryAfterKey, CKOperation, CKPartialErrorsByItemIDKey, CKRecordSavePolicy,
};
use objc2_foundation::{NSLocalizedDescriptionKey, NSNumber};

use super::*;
use crate::UNKNOWN_ITEM;

/// A database whose requests wait to be answered by hand.
pub(super) fn cloud() -> Cloud {
    Cloud {
        shared: Arc::new(Shared::kept()),
        priority: Priority::Control,
    }
}

/// The one request that went to the database since the last look.
pub(super) fn held(cloud: &Cloud) -> Held {
    let mut kept = cloud.shared.take_kept();
    assert_eq!(kept.len(), 1, "one request went");
    kept.remove(0)
}

/// The one operation that went to the database since the last look, as the kind it is.
pub(super) fn sent<T: DowncastTarget>(cloud: &Cloud) -> Retained<T> {
    let Held::Operation(run::Unstarted(operation)) = held(cloud) else {
        panic!("a database operation went");
    };
    operation
        .downcast::<T>()
        .unwrap_or_else(|_| panic!("an operation of the expected kind went"))
}

/// A block an operation's getter handed out, which the operation keeps while it lives.
pub(super) fn answer<B: ?Sized>(_operation: &CKOperation, block: *mut B) -> &B {
    // SAFETY: the operation holds a copy of every block set on it until it is dropped.
    unsafe { block.as_ref() }.expect("the request set its block")
}

/// A `done` closure and what it receives.
pub(super) fn waiting<T: Send + 'static>() -> (impl FnOnce(T) + Send + 'static, Receiver<T>) {
    let (sender, receiver) = channel();
    (
        move |result| {
            let _ = sender.send(result);
        },
        receiver,
    )
}

/// The error a `done` closure receives for a CloudKit error of `code` described as `text`.
pub(super) fn failed(code: isize, text: &str) -> crate::CloudError {
    crate::CloudError::CloudKit {
        code,
        description: text.to_owned(),
    }
}

pub(super) fn ptr<T>(object: &T) -> *mut T {
    std::ptr::from_ref(object).cast_mut()
}

/// A CloudKit error described as `text`.
pub(super) fn error(code: isize, text: &str) -> Retained<NSError> {
    error_with(code, text, &[], &[])
}

/// A CloudKit error described as `text`, with the further user info `keys` and `objects`.
pub(super) fn error_with(code: isize, text: &str, keys: &[&NSString], objects: &[&AnyObject]) -> Retained<NSError> {
    let text = NSString::from_str(text);
    // SAFETY: both are immutable constants the frameworks export.
    let (domain, described) = unsafe { (CKErrorDomain, NSLocalizedDescriptionKey) };
    let mut all_keys = vec![described];
    all_keys.extend_from_slice(keys);
    let text: &AnyObject = &text;
    let mut all_objects = vec![text];
    all_objects.extend_from_slice(objects);
    let info = NSDictionary::from_slices(&all_keys, &all_objects);
    // SAFETY: the user info maps string keys to objects, as NSError expects.
    unsafe { NSError::errorWithDomain_code_userInfo(domain, code, Some(&info)) }
}

/// CloudKit refusing as over its rate, asking to wait `after` seconds.
pub(super) fn busy(after: f64) -> Retained<NSError> {
    let after = NSNumber::new_f64(after);
    // SAFETY: an immutable constant CloudKit exports.
    let key = unsafe { CKErrorRetryAfterKey };
    error_with(7, "busy", &[key], &[&after])
}

/// A partial failure whose items, by record name, failed with these errors.
pub(super) fn partial(items: &[(&str, &NSError)]) -> Retained<NSError> {
    let ids: Vec<Retained<CKRecordID>> = items.iter().map(|(name, _)| record_id(name)).collect();
    let ids: Vec<&CKRecordID> = ids.iter().map(|id| &**id).collect();
    let errors: Vec<&NSError> = items.iter().map(|(_, error)| *error).collect();
    let items = NSDictionary::from_slices(&ids, &errors);
    // SAFETY: an immutable constant CloudKit exports.
    let key = unsafe { CKPartialErrorsByItemIDKey };
    error_with(PARTIAL_FAILURE, "partial", &[key], &[&items])
}

/// A record of type `Note` named `name` with `fields`, as CloudKit could answer it.
pub(super) fn record(name: &str, fields: &[(&str, Value)]) -> Retained<CKRecord> {
    let record =
        CKRecord::initWithRecordType_recordID(CKRecord::alloc(), &NSString::from_str("Note"), &record_id(name));
    for (key, value) in fields {
        set(&record, key, value, true);
    }
    record
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn names(ids: &NSArray<CKRecordID>) -> Vec<String> {
    ids.iter().map(|id| id.recordName().to_string()).collect()
}

fn strings(array: Option<Retained<NSArray<NSString>>>) -> Vec<String> {
    array
        .iter()
        .flat_map(|array| array.iter())
        .map(|key| key.to_string())
        .collect()
}

/// The records a save request carries.
fn saved(operation: &CKModifyRecordsOperation) -> Vec<Retained<CKRecord>> {
    // SAFETY: the request is only read.
    unsafe { operation.recordsToSave() }
        .map(|records| records.to_vec())
        .unwrap_or_default()
}

#[test]
fn a_save_overwrites_the_record_and_counts_what_it_wrote() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.save(
        "Note",
        "n1",
        &[("title", text("hello")), ("count", Value::Number(2.0))],
        done,
    );
    let operation = sent::<CKModifyRecordsOperation>(&cloud);
    // SAFETY: the request is only read.
    assert_eq!(unsafe { operation.savePolicy() }, CKRecordSavePolicy::AllKeys);
    // SAFETY: the request is only read.
    assert!(unsafe { operation.recordIDsToDelete() }.is_none());
    let records = saved(&operation);
    assert_eq!(records.len(), 1);
    assert_eq!(
        fields_of(&records[0], &[]),
        vec![
            ("count".to_owned(), Value::Number(2.0)),
            ("title".to_owned(), text("hello"))
        ]
    );
    assert!(result.try_recv().is_err(), "nothing answered yet");
    // SAFETY: the request is only read.
    let finish = answer(&operation, unsafe { operation.modifyRecordsCompletionBlock() });
    finish.call((null_mut(), null_mut(), null_mut()));
    finish.call((null_mut(), null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(())));
    assert!(result.try_recv().is_err(), "done runs once");
    let counts = cloud.stats().control;
    assert_eq!((counts.operations, counts.saved, counts.bytes_saved), (1, 1, 5));
}

#[test]
fn a_refused_twin_saves_the_records_again_plainly() {
    let cloud = cloud();
    let (done, result) = waiting();
    let secret = Value::Private {
        text: "secret".to_owned(),
        sealed: true,
    };
    cloud.save_all(&[("Note", "n1", &[("body", secret.clone())])], done);
    let first = sent::<CKModifyRecordsOperation>(&cloud);
    assert_eq!(fields_of(&saved(&first)[0], &[]), vec![("body".to_owned(), secret)]);
    let refused = partial(&[("n1", &error(12, "unknown field"))]);
    // SAFETY: the request is only read.
    answer(&first, unsafe { first.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), ptr(&*refused)));
    assert!(result.try_recv().is_err(), "the save goes again");
    assert!(!cloud.shared.sealing.allowed());
    let second = sent::<CKModifyRecordsOperation>(&cloud);
    assert_eq!(
        fields_of(&saved(&second)[0], &["body".to_owned()]),
        vec![("body".to_owned(), text("secret"))]
    );
    // SAFETY: the request is only read.
    answer(&second, unsafe { second.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(())));
    let counts = cloud.stats().control;
    assert_eq!((counts.operations, counts.saved, counts.bytes_saved), (2, 1, 6));
}

#[test]
fn a_secret_goes_only_into_the_encrypted_twin_and_fails_rather_than_go_plainly() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.save_secret("Access", "a1", "grant", "key", done);
    let operation = sent::<CKModifyRecordsOperation>(&cloud);
    let sealed = Value::Private {
        text: "key".to_owned(),
        sealed: true,
    };
    assert_eq!(
        fields_of(&saved(&operation)[0], &[]),
        vec![("grant".to_owned(), sealed)]
    );
    let refused = partial(&[("a1", &error(12, "unknown field"))]);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.modifyRecordsCompletionBlock() }).call((
        null_mut(),
        null_mut(),
        ptr(&*refused),
    ));
    assert!(matches!(result.try_recv(), Ok(Err(_))));
    assert!(cloud.shared.take_kept().is_empty(), "nothing goes again plainly");
}

#[test]
fn a_refusal_without_private_fields_fails_at_once() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.save("Note", "n1", &[("title", text("hello"))], done);
    let operation = sent::<CKModifyRecordsOperation>(&cloud);
    let refused = error(12, "Invalid arguments");
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.modifyRecordsCompletionBlock() }).call((
        null_mut(),
        null_mut(),
        ptr(&*refused),
    ));
    assert_eq!(result.try_recv(), Ok(Err(failed(12, "Invalid arguments"))));
    assert!(cloud.shared.take_kept().is_empty());
    assert!(cloud.shared.sealing.allowed());
}

#[test]
fn deleting_a_missing_record_succeeds_and_other_failures_do_not() {
    let cases = [
        (Some(error(UNKNOWN_ITEM, "Record not found")), Ok(())),
        (Some(error(9, "Not authenticated")), Err(failed(9, "Not authenticated"))),
        (None, Ok(())),
    ];
    for (error, expected) in cases {
        let cloud = cloud();
        let (done, result) = waiting();
        cloud.delete("gone", done);
        let operation = sent::<CKModifyRecordsOperation>(&cloud);
        // SAFETY: the request is only read.
        let ids = unsafe { operation.recordIDsToDelete() }.expect("ids to delete");
        assert_eq!(names(&ids), ["gone"]);
        assert!(saved(&operation).is_empty());
        let error = error.as_deref().map_or(null_mut(), ptr);
        // SAFETY: the request is only read.
        answer(&operation, unsafe { operation.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), error));
        assert_eq!(result.try_recv(), Ok(expected));
    }
}

#[test]
fn a_fetch_collects_the_records_that_exist_and_asks_for_their_twins() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.fetch_all(&["a".to_owned(), "b".to_owned()], &["title"], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    // SAFETY: the request is only read.
    let (ids, keys) = unsafe { (operation.recordIDs(), operation.desiredKeys()) };
    assert_eq!(names(&ids.expect("ids")), ["a", "b"]);
    assert_eq!(strings(keys), ["title", "titleSealed"]);
    // SAFETY: the request is only read.
    let each = answer(&operation, unsafe { operation.perRecordCompletionBlock() });
    let found = record("a", &[("title", text("A")), ("other", Value::Number(1.0))]);
    each.call((ptr(&*found), ptr(&*record_id("a")), null_mut()));
    let missing = error(UNKNOWN_ITEM, "Record not found");
    each.call((null_mut(), ptr(&*record_id("b")), ptr(&*missing)));
    each.call((null_mut(), null_mut(), null_mut()));
    let failure = partial(&[("b", &missing)]);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), ptr(&*failure)));
    assert_eq!(
        result.try_recv(),
        Ok(Ok(vec![("a".to_owned(), vec![("title".to_owned(), text("A"))])]))
    );
    assert_eq!(cloud.stats().control.fetched, 1);
}

#[test]
fn a_record_that_failed_fails_the_whole_fetch() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.fetch_all(&["a".to_owned()], &[], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    let conflict = error(14, "conflict");
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.perRecordCompletionBlock() }).call((
        null_mut(),
        ptr(&*record_id("a")),
        ptr(&*conflict),
    ));
    let failure = partial(&[("a", &conflict)]);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), ptr(&*failure)));
    assert_eq!(result.try_recv(), Ok(Err(failed(14, "conflict"))));
}

#[test]
fn a_failed_fetch_hands_back_its_error() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.fetch_all(&["a".to_owned()], &["title"], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    let failure = error(9, "Not authenticated");
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), ptr(&*failure)));
    assert_eq!(result.try_recv(), Ok(Err(failed(9, "Not authenticated"))));
}

#[test]
fn fetching_one_record_finds_its_fields_or_none() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.fetch("a", &[], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    // SAFETY: the request is only read.
    let keys = unsafe { operation.desiredKeys() };
    assert!(keys.is_none(), "no keys ask for every field");
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(None)));

    let (done, result) = waiting();
    cloud.fetch("b", &["title"], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    let found = record("b", &[("title", text("B"))]);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.perRecordCompletionBlock() }).call((
        ptr(&*found),
        ptr(&*record_id("b")),
        null_mut(),
    ));
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(Some(vec![("title".to_owned(), text("B"))]))));
}

#[test]
fn a_fetch_with_dates_leaves_out_what_a_new_record_lacks() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.fetch_modified(&["a".to_owned()], &["title"], done);
    let operation = sent::<CKFetchRecordsOperation>(&cloud);
    let found = record("a", &[("title", text("A"))]);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.perRecordCompletionBlock() }).call((
        ptr(&*found),
        ptr(&*record_id("a")),
        null_mut(),
    ));
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.fetchRecordsCompletionBlock() }).call((null_mut(), null_mut()));
    let records = result.try_recv().expect("answered").expect("fetched");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].name, "a");
    assert_eq!(records[0].modified, None, "only the server dates a record");
    assert_eq!(records[0].fields, vec![("title".to_owned(), text("A"))]);
}

#[test]
fn a_query_collects_every_match_and_asks_for_the_twins() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.query("Note", &["title"], done);
    let operation = sent::<CKQueryOperation>(&cloud);
    // SAFETY: the request is only read.
    let (query, keys) = unsafe { (operation.query(), operation.desiredKeys()) };
    // SAFETY: the query is only read.
    assert_eq!(unsafe { query.expect("a query").recordType() }.to_string(), "Note");
    assert_eq!(strings(keys), ["title", "titleSealed"]);
    // SAFETY: the request is only read.
    let matched = answer(&operation, unsafe { operation.recordMatchedBlock() });
    let (id, found) = (record_id("a"), record("a", &[("title", text("A"))]));
    matched.call((NonNull::from(&*id), ptr(&*found), null_mut()));
    let (other, missing) = (record_id("b"), error(UNKNOWN_ITEM, "Record not found"));
    matched.call((NonNull::from(&*other), null_mut(), ptr(&*missing)));
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.queryCompletionBlock() }).call((null_mut(), null_mut()));
    assert_eq!(
        result.try_recv(),
        Ok(Ok(vec![("a".to_owned(), vec![("title".to_owned(), text("A"))])]))
    );
    let counts = cloud.stats().control;
    assert_eq!((counts.operations, counts.fetched), (1, 1));
}

#[test]
fn a_failed_query_hands_back_its_error() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.query("Note", &[], done);
    let operation = sent::<CKQueryOperation>(&cloud);
    // SAFETY: the request is only read.
    assert!(unsafe { operation.desiredKeys() }.is_none());
    let failure = error(9, "Not authenticated");
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.queryCompletionBlock() }).call((null_mut(), ptr(&*failure)));
    assert_eq!(result.try_recv(), Ok(Err(failed(9, "Not authenticated"))));
}

#[test]
fn a_query_with_dates_reads_every_field() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.query_modified("Note", &[], done);
    let operation = sent::<CKQueryOperation>(&cloud);
    let (id, found) = (
        record_id("a"),
        record("a", &[("title", text("A")), ("count", Value::Number(3.0))]),
    );
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.recordMatchedBlock() }).call((NonNull::from(&*id), ptr(&*found), null_mut()));
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.queryCompletionBlock() }).call((null_mut(), null_mut()));
    let records = result.try_recv().expect("answered").expect("queried");
    assert_eq!(records.len(), 1);
    assert_eq!((records[0].name.as_str(), records[0].modified), ("a", None));
    assert_eq!(
        records[0].fields,
        vec![
            ("count".to_owned(), Value::Number(3.0)),
            ("title".to_owned(), text("A"))
        ]
    );
}

#[test]
fn without_a_container_the_account_cannot_be_determined() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.account(done);
    assert_eq!(result.try_recv(), Ok(Ok(Account::Unknown)));
}

#[test]
fn handles_of_other_priorities_share_the_database_and_count_apart() {
    let cloud = cloud();
    let bulk = cloud.at(Priority::Bulk);
    let (done, result) = waiting();
    bulk.delete("old", done);
    let operation = sent::<CKModifyRecordsOperation>(&cloud);
    // SAFETY: the request is only read.
    answer(&operation, unsafe { operation.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(())));
    let stats = cloud.stats();
    assert_eq!((stats.bulk.operations, stats.control.operations), (1, 0));
    assert_eq!(stats, bulk.stats());
    assert!(format!("{cloud:?}").contains("Shared"));
}

#[test]
fn a_busy_answer_holds_the_next_request_back_until_its_wait_is_over() {
    let cloud = cloud();
    let (done, result) = waiting();
    cloud.delete("a", done);
    let first = sent::<CKModifyRecordsOperation>(&cloud);
    let refused = busy(0.5);
    // SAFETY: the request is only read.
    answer(&first, unsafe { first.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), ptr(&*refused)));
    let waits = crate::CloudError::RetryAfter {
        code: 7,
        description: "busy".into(),
        milliseconds: 500,
    };
    assert_eq!(result.try_recv(), Ok(Err(waits)), "the wait stays with the error");
    assert_eq!(cloud.stats().control.busy, 1);
    let (done, _result) = waiting();
    cloud.delete("b", done);
    assert!(cloud.shared.take_kept().is_empty(), "the next request waits");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut kept = Vec::new();
    while kept.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        kept = cloud.shared.take_kept();
    }
    assert_eq!(kept.len(), 1, "it went once the wait was over");
    assert!(cloud.stats().control.waited_ms >= 400);
}

#[test]
fn a_refusal_of_the_schema_is_told_apart_from_other_failures() {
    assert!(refuses_twins(&error(15, "rejected")));
    assert!(refuses_twins(&partial(&[("a", &error(12, "invalid"))])));
    assert!(!refuses_twins(&partial(&[("a", &error(14, "changed"))])));
    assert!(!refuses_twins(&error(7, "busy")));
}

#[test]
fn every_key_asked_for_brings_its_twin() {
    let keys = desired(&["a".to_owned(), "b".to_owned()]);
    assert_eq!(strings(Some(keys)), ["a", "aSealed", "b", "bSealed"]);
}

#[test]
fn a_refusal_after_the_container_took_the_twin_fails_rather_than_leave_a_plain_text_behind_it() {
    let cloud = cloud();
    let secret = |text: &str| Value::Private {
        text: text.to_owned(),
        sealed: true,
    };
    let (done, result) = waiting();
    cloud.save("Note", "n1", &[("body", secret("old"))], done);
    let first = sent::<CKModifyRecordsOperation>(&cloud);
    // SAFETY: the request is only read.
    answer(&first, unsafe { first.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), null_mut()));
    assert_eq!(result.try_recv(), Ok(Ok(())));

    let (done, result) = waiting();
    cloud.save("Note", "n1", &[("body", secret("new"))], done);
    let second = sent::<CKModifyRecordsOperation>(&cloud);
    let refused = error(15, "rejected");
    // SAFETY: the request is only read.
    answer(&second, unsafe { second.modifyRecordsCompletionBlock() }).call((null_mut(), null_mut(), ptr(&*refused)));
    assert_eq!(result.try_recv(), Ok(Err(failed(15, "rejected"))));
    assert!(cloud.shared.take_kept().is_empty(), "nothing goes again plainly");
    assert!(cloud.shared.sealing.allowed(), "the next save is encrypted again");
}
