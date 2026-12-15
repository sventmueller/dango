use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use objc2::rc::Retained;
use objc2::{AnyThread, Message};
use objc2_cloud_kit::{
    CKAccountStatus, CKContainer, CKDatabaseOperation, CKFetchRecordsOperation, CKModifyRecordsOperation, CKQuery,
    CKQueryCursor, CKQueryOperation, CKRecord, CKRecordID, CKRecordSavePolicy,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSPredicate, NSString};

use crate::seal;
use crate::{Account, CloudError, Counts, Fields, Once, PARTIAL_FAILURE, Priority, Record, Stats, Value};

mod fields;
mod run;
mod subscription;
#[cfg(test)]
mod tests;

use fields::{fields_of, record_id, saved_bytes, set};
use run::{Held, SendBlock, Shared, Unstarted, error_of, is_missing, partial_errors, promptly};
pub use subscription::{Push, fields_of_push, record_of_push};

/// A record to save, owned, so that a save the container refused for an encrypted twin can go again plainly.
type Owned = (String, String, Vec<(String, Value)>);

/// How a query turns a record into its result.
type Map<T> = Box<dyn Fn(String, &CKRecord, Fields) -> T + Send + Sync>;
type Done<T> = Box<dyn FnOnce(Result<Vec<T>, CloudError>) + Send>;

/// What a query collects over its pages.
struct Pages<T> {
    keys: Vec<String>,
    map: Map<T>,
    found: Mutex<Vec<T>>,
    done: Once<Done<T>>,
}

/// A query result with its server modification time in seconds since 1970, if known.
pub struct DatedRecord {
    /// The record name in the default zone.
    pub name: String,
    /// When the record was last written.
    pub modified: Option<f64>,
    pub fields: Fields,
}

/// The private database of one CloudKit container, as a handle whose requests go with one [`Priority`]; clones and
/// [`Cloud::at`] share the database, its queues and its [`Stats`].
#[derive(Debug, Clone)]
pub struct Cloud {
    shared: Arc<Shared>,
    priority: Priority,
}

impl Cloud {
    /// The private database of `container`, an identifier such as `iCloud.com.example.app`, with requests of
    /// [`Priority::Control`]; the app's entitlements must list it, CloudKit raises an exception otherwise.
    pub fn new(container: &str) -> Cloud {
        let identifier = NSString::from_str(container);
        // SAFETY: the identifier is a valid NSString; the method returns a retained container.
        let container = unsafe { CKContainer::containerWithIdentifier(&identifier) };
        // SAFETY: the container is valid and the property is only read here, once.
        let database = unsafe { container.privateCloudDatabase() };
        Cloud {
            shared: Arc::new(Shared::new(container, database)),
            priority: Priority::Control,
        }
    }

    /// The same database, with requests of `priority`.
    pub fn at(&self, priority: Priority) -> Cloud {
        Cloud {
            shared: Arc::clone(&self.shared),
            priority,
        }
    }

    /// What the requests of this database did so far, by priority.
    pub fn stats(&self) -> Stats {
        self.shared.stats()
    }

    /// Runs `operation` once the scheduler lets this handle's priority go.
    fn add(&self, operation: &CKDatabaseOperation) {
        self.submit(Held::Operation(Unstarted(operation.retain())));
    }

    fn submit(&self, request: Held) {
        self.shared.submit(self.priority, request);
    }

    /// Notes that a request of this handle ended with `error`, or went through when it is `None`.
    fn finished(&self, error: Option<&NSError>) {
        self.shared.finished(self.priority, error);
    }

    fn count(&self, count: impl FnOnce(&mut Counts)) {
        self.shared.count(self.priority, count);
    }

    /// The state of the iCloud account on this device.
    pub fn account(&self, done: impl FnOnce(Result<Account, CloudError>) + Send + 'static) {
        let done = Once::new(done);
        let block = SendBlock::new(move |status: CKAccountStatus, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(error_of(error)),
                None => Ok(Account::from_status(status.0)),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        self.shared.account_status(&block);
    }

    /// Saves record `name` of type `kind` with `fields` in the default zone, creating it or overwriting the keys given
    /// of an existing one; keys not given keep their values.
    pub fn save(
        &self,
        kind: &str,
        name: &str,
        fields: &[(&str, Value)],
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        self.save_all(&[(kind, name, fields)], done);
    }

    /// Saves each `(kind, name, fields)` of `records` as [`Cloud::save`] does, all in one request; one the container
    /// refuses for an encrypted twin goes again plainly.
    pub fn save_all(&self, records: &[Record<'_>], done: impl FnOnce(Result<(), CloudError>) + Send + 'static) {
        let owned: Vec<Owned> = records
            .iter()
            .map(|(kind, name, fields)| {
                let fields = fields.iter().map(|(key, value)| ((*key).to_owned(), value.clone()));
                ((*kind).to_owned(), (*name).to_owned(), fields.collect())
            })
            .collect();
        modify(self.clone(), owned, Box::new(done));
    }

    /// Saves record `name` of type `kind` with `text` in the encrypted twin of field `key`, as a [`Value::Private`] that
    /// is sealed; unlike [`Cloud::save`] it fails rather than write the text plainly when the container refuses the twin.
    pub fn save_secret(
        &self,
        kind: &str,
        name: &str,
        key: &str,
        text: &str,
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
    ) {
        // SAFETY: type and id are valid; the record is freshly allocated.
        let record = unsafe {
            CKRecord::initWithRecordType_recordID(CKRecord::alloc(), &NSString::from_str(kind), &record_id(name))
        };
        seal::set_private(&record, key, text, true, true);
        let records = NSArray::from_retained_slice(&[record]);
        // SAFETY: the array holds a valid record; nothing is deleted.
        let operation = unsafe {
            CKModifyRecordsOperation::initWithRecordsToSave_recordIDsToDelete(
                CKModifyRecordsOperation::alloc(),
                Some(&records),
                None,
            )
        };
        // SAFETY: the operation is not running yet, so nothing else touches it.
        unsafe { operation.setSavePolicy(CKRecordSavePolicy::AllKeys) };
        promptly(&operation);
        let (cloud, done) = (self.clone(), Once::new(done));
        let block = SendBlock::new(
            move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                cloud.finished(error);
                if let Some(done) = done.take() {
                    done(error.map_or(Ok(()), |error| Err(error_of(error))));
                }
            },
        );
        // SAFETY: the operation is not running yet; the block is copied and Send.
        unsafe { operation.setModifyRecordsCompletionBlock(Some(&block)) };
        self.add(&operation);
    }

    /// Deletes record `name` of the default zone; deleting one that does not exist succeeds.
    pub fn delete(&self, name: &str, done: impl FnOnce(Result<(), CloudError>) + Send + 'static) {
        let ids = NSArray::from_retained_slice(&[record_id(name)]);
        // SAFETY: the array holds a valid id; nothing is saved.
        let operation = unsafe {
            CKModifyRecordsOperation::initWithRecordsToSave_recordIDsToDelete(
                CKModifyRecordsOperation::alloc(),
                None,
                Some(&ids),
            )
        };
        promptly(&operation);
        let (cloud, done) = (self.clone(), Once::new(done));
        let block = SendBlock::new(
            move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                cloud.finished(error);
                let result = match error {
                    Some(error) if is_missing(error) => Ok(()),
                    Some(error) => Err(error_of(error)),
                    None => Ok(()),
                };
                if let Some(done) = done.take() {
                    done(result);
                }
            },
        );
        // SAFETY: the operation is not running yet; the block is copied and Send.
        unsafe { operation.setModifyRecordsCompletionBlock(Some(&block)) };
        self.add(&operation);
    }

    /// The fields `keys` of record `name`, all of them when `keys` is empty, or `None` when there is no such record.
    /// Fields of other types than number, text and asset are left out.
    pub fn fetch(
        &self,
        name: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Option<Fields>, CloudError>) + Send + 'static,
    ) {
        self.fetch_all(&[name.to_owned()], keys, move |found| {
            done(found.map(|records| records.into_iter().next().map(|(_, fields)| fields)));
        });
    }

    /// The records of `names` that exist, by name, with their fields `keys` as [`Cloud::fetch`] reads them, in one
    /// request; unlike a query it sees a record as soon as it is saved.
    pub fn fetch_all(
        &self,
        names: &[String],
        keys: &[&str],
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        self.fetch_records(names, keys, |name, _, fields| (name, fields), done);
    }

    /// Like [`Cloud::fetch_all`], including each record's server modification time in seconds since 1970, if known.
    pub fn fetch_modified(
        &self,
        names: &[String],
        keys: &[&str],
        done: impl FnOnce(Result<Vec<DatedRecord>, CloudError>) + Send + 'static,
    ) {
        self.fetch_records(
            names,
            keys,
            |name, record, fields| {
                // SAFETY: the record stays valid throughout CloudKit's per-record callback.
                let modified = unsafe { record.modificationDate() }.map(|date| date.timeIntervalSince1970());
                DatedRecord { name, modified, fields }
            },
            done,
        );
    }

    fn fetch_records<T: Send + 'static>(
        &self,
        names: &[String],
        keys: &[&str],
        map: impl Fn(String, &CKRecord, Fields) -> T + Send + Sync + 'static,
        done: impl FnOnce(Result<Vec<T>, CloudError>) + Send + 'static,
    ) {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
        let ids: Vec<Retained<CKRecordID>> = names.iter().map(|name| record_id(name)).collect();
        // SAFETY: the array holds valid ids; the operation is freshly allocated.
        let operation = unsafe {
            CKFetchRecordsOperation::initWithRecordIDs(
                CKFetchRecordsOperation::alloc(),
                &NSArray::from_retained_slice(&ids),
            )
        };
        if !keys.is_empty() {
            // SAFETY: the operation is not running yet and the array holds field names.
            unsafe { operation.setDesiredKeys(Some(&desired(&keys))) };
        }
        promptly(&operation);
        let found = Arc::new(Mutex::new((Vec::new(), None::<CloudError>)));
        let collect = {
            let (found, cloud) = (Arc::clone(&found), self.clone());
            SendBlock::new(move |record: *mut CKRecord, id: *mut CKRecordID, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or objects that stay valid for the call.
                let (record, id, error) = unsafe { (record.as_ref(), id.as_ref(), error.as_ref()) };
                let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                match (record, id, error) {
                    (_, _, Some(error)) if is_missing(error) => {}
                    (_, _, Some(error)) => found.1 = Some(error_of(error)),
                    (Some(record), Some(id), None) => {
                        // SAFETY: the id is only read here.
                        let name = unsafe { id.recordName() }.to_string();
                        found.0.push(map(name, record, fields_of(record, &keys)));
                        cloud.count(|counts| counts.fetched += 1);
                    }
                    _ => {}
                }
            })
        };
        let (cloud, done) = (self.clone(), Once::new(done));
        let finish = SendBlock::new(move |_: *mut NSDictionary<CKRecordID, CKRecord>, error: *mut NSError| {
            let (records, failed) = std::mem::take(&mut *found.lock().unwrap_or_else(PoisonError::into_inner));
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let error = unsafe { error.as_ref() };
            cloud.finished(error);
            let result = match (error, failed) {
                (Some(error), _) if error.code() != PARTIAL_FAILURE => Err(error_of(error)),
                (_, Some(failed)) => Err(failed),
                _ => Ok(records),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the operation is not running yet; the blocks are copied and Send.
        unsafe {
            operation.setPerRecordCompletionBlock(Some(&collect));
            operation.setFetchRecordsCompletionBlock(Some(&finish));
        }
        self.add(&operation);
    }

    /// Every record of type `kind` in the default zone by name, with their fields `keys` as [`Cloud::fetch`] reads them.
    /// The type's record names must be queryable in the container's schema.
    pub fn query(
        &self,
        kind: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Vec<(String, Fields)>, CloudError>) + Send + 'static,
    ) {
        self.query_records(kind, keys, |name, _, fields| (name, fields), done);
    }

    /// Like [`Cloud::query`], including each record's server modification time in seconds since 1970, if known.
    pub fn query_modified(
        &self,
        kind: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Vec<DatedRecord>, CloudError>) + Send + 'static,
    ) {
        self.query_records(
            kind,
            keys,
            |name, record, fields| {
                // SAFETY: the record stays valid throughout CloudKit's result callback.
                let modified = unsafe { record.modificationDate() }.map(|date| date.timeIntervalSince1970());
                DatedRecord { name, modified, fields }
            },
            done,
        );
    }

    fn query_records<T: Send + 'static>(
        &self,
        kind: &str,
        keys: &[&str],
        map: impl Fn(String, &CKRecord, Fields) -> T + Send + Sync + 'static,
        done: impl FnOnce(Result<Vec<T>, CloudError>) + Send + 'static,
    ) {
        // SAFETY: type and predicate are valid; the query is freshly allocated.
        let query = unsafe {
            CKQuery::initWithRecordType_predicate(
                CKQuery::alloc(),
                &NSString::from_str(kind),
                &NSPredicate::predicateWithValue(true),
            )
        };
        // SAFETY: the query is valid and not shared.
        let operation = unsafe { CKQueryOperation::initWithQuery(CKQueryOperation::alloc(), &query) };
        let pages = Pages {
            keys: keys.iter().map(|key| (*key).to_owned()).collect(),
            map: Box::new(map),
            found: Mutex::new(Vec::new()),
            done: Once::new(Box::new(done)),
        };
        query_page(self.clone(), &operation, Arc::new(pages));
    }
}

/// The field names a request asks for: `keys` and their encrypted twins.
fn desired(keys: &[String]) -> Retained<NSArray<NSString>> {
    let desired: Vec<Retained<NSString>> = (seal::with_twins(keys).iter())
        .map(|key| NSString::from_str(key))
        .collect();
    NSArray::from_retained_slice(&desired)
}

/// Runs one page of a query on `cloud`, and the next page from its cursor when there is one.
fn query_page<T: Send + 'static>(cloud: Cloud, operation: &CKQueryOperation, pages: Arc<Pages<T>>) {
    if !pages.keys.is_empty() {
        // Without desired keys CloudKit also downloads every asset of every record.
        // SAFETY: the operation is not running yet and the array holds field names.
        unsafe { operation.setDesiredKeys(Some(&desired(&pages.keys))) };
    }
    promptly(operation);
    let collect = {
        let (pages, cloud) = (Arc::clone(&pages), cloud.clone());
        SendBlock::new(move |id: NonNull<CKRecordID>, record: *mut CKRecord, _: *mut NSError| {
            // SAFETY: CloudKit passes a valid id and nil or a record that stay valid for the call.
            let (id, record) = unsafe { (id.as_ref(), record.as_ref()) };
            if let Some(record) = record {
                // SAFETY: the id is only read here.
                let name = unsafe { id.recordName() }.to_string();
                let found = (pages.map)(name, record, fields_of(record, &pages.keys));
                pages.found.lock().unwrap_or_else(PoisonError::into_inner).push(found);
                cloud.count(|counts| counts.fetched += 1);
            }
        })
    };
    let next = cloud.clone();
    let finish = SendBlock::new(move |cursor: *mut CKQueryCursor, error: *mut NSError| {
        // SAFETY: CloudKit passes nil or objects that stay valid for the call.
        let (cursor, error) = unsafe { (cursor.as_ref(), error.as_ref()) };
        next.finished(error);
        let result = match (error, cursor) {
            (Some(error), _) => Err(error_of(error)),
            (None, Some(cursor)) => {
                // SAFETY: the cursor is CloudKit's answer; the operation is freshly allocated.
                let operation = unsafe { CKQueryOperation::initWithCursor(CKQueryOperation::alloc(), cursor) };
                query_page(next.clone(), &operation, Arc::clone(&pages));
                return;
            }
            (None, None) => Ok(std::mem::take(
                &mut *pages.found.lock().unwrap_or_else(PoisonError::into_inner),
            )),
        };
        if let Some(done) = pages.done.take() {
            done(result);
        }
    });
    // SAFETY: the operation is not running yet; the blocks are copied and Send.
    unsafe {
        operation.setRecordMatchedBlock(Some(&collect));
        operation.setQueryCompletionBlock(Some(&finish));
    }
    cloud.add(operation);
}

/// Saves `records` in one request on `cloud`, with encrypted twins while its sealing allows them; a request the
/// container refuses for a twin goes once more plainly.
fn modify(cloud: Cloud, records: Vec<Owned>, done: Box<dyn FnOnce(Result<(), CloudError>) + Send>) {
    let allowed = cloud.shared.sealing.allowed();
    let private =
        (records.iter()).any(|(_, _, fields)| fields.iter().any(|(_, value)| matches!(value, Value::Private { .. })));
    let built: Vec<Retained<CKRecord>> = records
        .iter()
        .map(|(kind, name, fields)| {
            // SAFETY: type and id are valid; the record is freshly allocated.
            let record = unsafe {
                CKRecord::initWithRecordType_recordID(CKRecord::alloc(), &NSString::from_str(kind), &record_id(name))
            };
            for (key, value) in fields {
                set(&record, key, value, allowed);
            }
            record
        })
        .collect();
    let built = NSArray::from_retained_slice(&built);
    // SAFETY: the array holds valid records; nothing is deleted.
    let operation = unsafe {
        CKModifyRecordsOperation::initWithRecordsToSave_recordIDsToDelete(
            CKModifyRecordsOperation::alloc(),
            Some(&built),
            None,
        )
    };
    // The convenience saveRecord refuses to replace a record it did not fetch first, AllKeys overwrites it.
    // SAFETY: the operation is not running yet, so nothing else touches it.
    unsafe { operation.setSavePolicy(CKRecordSavePolicy::AllKeys) };
    promptly(&operation);
    let again = Once::new((cloud.clone(), records, done));
    let block = SendBlock::new(
        move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let error = unsafe { error.as_ref() };
            let Some((cloud, records, done)) = again.take() else {
                return;
            };
            cloud.finished(error);
            match error {
                Some(error) if allowed && private && refuses_twins(error) => {
                    eprintln!(
                        "ide-cloud: encrypted fields refused, writing plainly: {}",
                        error_of(error)
                    );
                    cloud.shared.sealing.refused();
                    modify(cloud, records, done);
                }
                Some(error) => done(Err(error_of(error))),
                None => {
                    let bytes = (records.iter())
                        .map(|(_, _, fields)| saved_bytes(fields))
                        .fold(0, u64::saturating_add);
                    cloud.count(|counts| {
                        counts.saved += u64::try_from(records.len()).unwrap_or(u64::MAX);
                        counts.bytes_saved = counts.bytes_saved.saturating_add(bytes);
                    });
                    done(Ok(()));
                }
            }
        },
    );
    // SAFETY: the operation is not running yet; the block is copied and Send.
    unsafe { operation.setModifyRecordsCompletionBlock(Some(&block)) };
    cloud.add(&operation);
}

/// Whether `error`, or an item's error of a partial failure, is how a container refuses a field its schema lacks.
fn refuses_twins(error: &NSError) -> bool {
    seal::REFUSED.contains(&error.code())
        || partial_errors(error)
            .iter()
            .any(|item| seal::REFUSED.contains(&item.code()))
}
