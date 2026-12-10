use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, Message};
use objc2_cloud_kit::{
    CKAccountStatus, CKAsset, CKContainer, CKDatabase, CKDatabaseOperation, CKErrorDomain, CKErrorRetryAfterKey,
    CKFetchRecordsOperation, CKModifyRecordsOperation, CKNotification, CKNotificationInfo, CKOperation,
    CKOperationConfiguration, CKPartialErrorsByItemIDKey, CKQuery, CKQueryCursor, CKQueryNotification,
    CKQueryOperation, CKQuerySubscription, CKQuerySubscriptionOptions, CKRecord, CKRecordID, CKRecordSavePolicy,
    CKRecordValue, CKSubscription,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSPredicate, NSQualityOfService, NSString, NSURL};

use crate::gate::{Failure, Gate};
use crate::{Account, Fields, Once, PARTIAL_FAILURE, Record, UNKNOWN_ITEM, Value, copy_out, describe};

/// A query result with its server modification time in seconds since 1970, if known.
pub struct DatedRecord {
    /// The record name in the default zone.
    pub name: String,
    /// When the record was last written.
    pub modified: Option<f64>,
    /// The requested fields.
    pub fields: Fields,
}

/// The private database of one CloudKit container.
#[derive(Debug)]
pub struct Cloud {
    container: Retained<CKContainer>,
    database: Retained<CKDatabase>,
    gate: Arc<Gate>,
}

impl Cloud {
    /// The private database of `container`, an identifier such as `iCloud.com.example.app`; the app's entitlements must
    /// list it, CloudKit raises an exception otherwise.
    pub fn new(container: &str) -> Cloud {
        let identifier = NSString::from_str(container);
        // SAFETY: the identifier is a valid NSString; the method returns a retained container.
        let container = unsafe { CKContainer::containerWithIdentifier(&identifier) };
        // SAFETY: the container is valid and the property is only read here, once.
        let database = unsafe { container.privateCloudDatabase() };
        Cloud {
            container,
            database,
            gate: Arc::default(),
        }
    }

    /// Runs `operation`, once CloudKit's last request to wait has passed.
    fn add(&self, operation: &CKDatabaseOperation) {
        let wait = self.gate.wait(Instant::now());
        if wait.is_zero() {
            // SAFETY: the operation is configured and added once.
            unsafe { self.database.addOperation(operation) };
            return;
        }
        let held = Held(operation.retain());
        let database = self.database.clone();
        let started = std::thread::Builder::new()
            .name("ide-cloud-wait".to_owned())
            .spawn(move || {
                std::thread::sleep(wait);
                let Held(operation) = held;
                // SAFETY: the operation is configured and added once.
                unsafe { database.addOperation(&operation) };
            });
        if let Err(why) = started {
            eprintln!("ide-cloud: no thread to hold a request back: {why}");
        }
    }

    /// The state of the iCloud account on this device.
    pub fn account(&self, done: impl FnOnce(Result<Account, String>) + Send + 'static) {
        let done = Once::new(done);
        let block = RcBlock::new(move |status: CKAccountStatus, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(text_of(error)),
                None => Ok(Account::from_status(status.0)),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the block is Send, as the method requires, since `done` is Send.
        unsafe { self.container.accountStatusWithCompletionHandler(&block) };
    }

    /// Saves record `name` of type `kind` with `fields` in the default zone, creating it or overwriting the keys given
    /// of an existing one; keys not given keep their values.
    pub fn save(
        &self,
        kind: &str,
        name: &str,
        fields: &[(&str, Value)],
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        self.save_all(&[(kind, name, fields)], done);
    }

    /// Saves each `(kind, name, fields)` of `records` as [`Cloud::save`] does, all in one request.
    pub fn save_all(&self, records: &[Record<'_>], done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let records: Vec<Retained<CKRecord>> = records
            .iter()
            .map(|(kind, name, fields)| {
                // SAFETY: type and id are valid; the record is freshly allocated.
                let record = unsafe {
                    CKRecord::initWithRecordType_recordID(
                        CKRecord::alloc(),
                        &NSString::from_str(kind),
                        &record_id(name),
                    )
                };
                for (key, value) in *fields {
                    set(&record, key, value);
                }
                record
            })
            .collect();
        let records = NSArray::from_retained_slice(&records);
        // SAFETY: the array holds valid records; nothing is deleted.
        let operation = unsafe {
            CKModifyRecordsOperation::initWithRecordsToSave_recordIDsToDelete(
                CKModifyRecordsOperation::alloc(),
                Some(&records),
                None,
            )
        };
        // The convenience saveRecord refuses to replace a record it did not fetch first, AllKeys overwrites it.
        // SAFETY: the operation is not running yet, so nothing else touches it.
        unsafe { operation.setSavePolicy(CKRecordSavePolicy::AllKeys) };
        promptly(&operation);
        let done = Once::new(done);
        let gate = Arc::clone(&self.gate);
        let block = RcBlock::new(
            move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                note(&gate, error);
                let result = match error {
                    Some(error) => Err(text_of(error)),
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

    /// Deletes record `name` of the default zone; deleting one that does not exist succeeds.
    pub fn delete(&self, name: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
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
        let done = Once::new(done);
        let gate = Arc::clone(&self.gate);
        let block = RcBlock::new(
            move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                note(&gate, error);
                let result = match error {
                    Some(error) if is_missing(error) => Ok(()),
                    Some(error) => Err(text_of(error)),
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
    pub fn fetch(&self, name: &str, keys: &[&str], done: impl FnOnce(Result<Option<Fields>, String>) + Send + 'static) {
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
        done: impl FnOnce(Result<Vec<(String, Fields)>, String>) + Send + 'static,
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
            let desired: Vec<Retained<NSString>> = keys.iter().map(|key| NSString::from_str(key)).collect();
            // SAFETY: the operation is not running yet and the array holds field names.
            unsafe { operation.setDesiredKeys(Some(&NSArray::from_retained_slice(&desired))) };
        }
        promptly(&operation);
        let found = Arc::new(Mutex::new((Vec::new(), None::<String>)));
        let collect = {
            let found = Arc::clone(&found);
            RcBlock::new(move |record: *mut CKRecord, id: *mut CKRecordID, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or objects that stay valid for the call.
                let (record, id, error) = unsafe { (record.as_ref(), id.as_ref(), error.as_ref()) };
                let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                match (record, id, error) {
                    (_, _, Some(error)) if is_missing(error) => {}
                    (_, _, Some(error)) => found.1 = Some(text_of(error)),
                    (Some(record), Some(id), None) => {
                        // SAFETY: the id is only read here.
                        let name = unsafe { id.recordName() }.to_string();
                        found.0.push((name, fields_of(record, &keys)));
                    }
                    _ => {}
                }
            })
        };
        let done = Once::new(done);
        let gate = Arc::clone(&self.gate);
        let finish = RcBlock::new(move |_: *mut NSDictionary<CKRecordID, CKRecord>, error: *mut NSError| {
            let (records, failed) = std::mem::take(&mut *found.lock().unwrap_or_else(PoisonError::into_inner));
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let error = unsafe { error.as_ref() };
            note(&gate, error);
            let result = match (error, failed) {
                (Some(error), _) if error.code() != PARTIAL_FAILURE => Err(text_of(error)),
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
        done: impl FnOnce(Result<Vec<(String, Fields)>, String>) + Send + 'static,
    ) {
        self.query_records(kind, keys, |name, _, fields| (name, fields), done);
    }

    /// Like [`Cloud::query`], including each record's server modification time in seconds since 1970, if known.
    pub fn query_modified(
        &self,
        kind: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Vec<DatedRecord>, String>) + Send + 'static,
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
        done: impl FnOnce(Result<Vec<T>, String>) + Send + 'static,
    ) {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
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
        if !keys.is_empty() {
            let desired: Vec<Retained<NSString>> = keys.iter().map(|key| NSString::from_str(key)).collect();
            // Without desired keys CloudKit also downloads every asset of every record.
            // SAFETY: the operation is not running yet and the array holds field names.
            unsafe { operation.setDesiredKeys(Some(&NSArray::from_retained_slice(&desired))) };
        }
        promptly(&operation);
        let found = Arc::new(Mutex::new(Vec::new()));
        let collect = {
            let found = Arc::clone(&found);
            RcBlock::new(move |id: NonNull<CKRecordID>, record: *mut CKRecord, _: *mut NSError| {
                // SAFETY: CloudKit passes a valid id and nil or a record that stay valid for the call.
                let (id, record) = unsafe { (id.as_ref(), record.as_ref()) };
                if let Some(record) = record {
                    // SAFETY: the id is only read here.
                    let name = unsafe { id.recordName() }.to_string();
                    let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                    found.push(map(name, record, fields_of(record, &keys)));
                }
            })
        };
        let done = Once::new(done);
        let gate = Arc::clone(&self.gate);
        let finish = RcBlock::new(move |_: *mut CKQueryCursor, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let error = unsafe { error.as_ref() };
            note(&gate, error);
            let result = match error {
                Some(error) => Err(text_of(error)),
                None => Ok(std::mem::take(
                    &mut *found.lock().unwrap_or_else(PoisonError::into_inner),
                )),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the operation is not running yet; the blocks are copied and Send.
        unsafe {
            operation.setRecordMatchedBlock(Some(&collect));
            operation.setQueryCompletionBlock(Some(&finish));
        }
        self.add(&operation);
    }

    /// Subscribes with id `id` to records of type `kind`; saving an existing id replaces that subscription.
    pub fn subscribe(
        &self,
        id: &str,
        kind: &str,
        push: Push<'_>,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        let predicate = NSPredicate::predicateWithValue(true);
        let options = match push {
            Push::Silent => {
                CKQuerySubscriptionOptions::FiresOnRecordCreation | CKQuerySubscriptionOptions::FiresOnRecordUpdate
            }
            Push::Alert { .. } => CKQuerySubscriptionOptions::FiresOnRecordCreation,
        };
        // SAFETY: type, predicate and id are valid; the subscription is freshly allocated.
        let subscription = unsafe {
            CKQuerySubscription::initWithRecordType_predicate_subscriptionID_options(
                CKQuerySubscription::alloc(),
                &NSString::from_str(kind),
                &predicate,
                &NSString::from_str(id),
                options,
            )
        };
        // SAFETY: a fresh notification info that only this function touches.
        let info = unsafe { CKNotificationInfo::new() };
        match push {
            // SAFETY: as above, the info is not shared yet.
            Push::Silent => unsafe { info.setShouldSendContentAvailable(true) },
            Push::Alert {
                title,
                body,
                category,
                keys,
            } => {
                // A localization key the app does not translate serves as the format itself.
                let format = NSString::from_str("%1$@");
                // SAFETY: as above, the info is not shared yet.
                unsafe {
                    info.setTitleLocalizationKey(Some(&format));
                    info.setTitleLocalizationArgs(Some(&NSArray::from_retained_slice(&[NSString::from_str(title)])));
                    info.setAlertLocalizationKey(Some(&format));
                    info.setAlertLocalizationArgs(Some(&NSArray::from_retained_slice(&[NSString::from_str(body)])));
                    info.setSoundName(Some(&NSString::from_str("default")));
                    info.setShouldSendContentAvailable(true);
                    if let Some(category) = category {
                        info.setCategory(Some(&NSString::from_str(category)));
                    }
                    if !keys.is_empty() {
                        let keys: Vec<Retained<NSString>> = keys.iter().map(|key| NSString::from_str(key)).collect();
                        info.setDesiredKeys(Some(&NSArray::from_retained_slice(&keys)));
                    }
                }
            }
        }
        // SAFETY: the subscription is not shared yet; it copies the info.
        unsafe { subscription.setNotificationInfo(Some(&info)) };
        let done = Once::new(done);
        let block = RcBlock::new(move |_: *mut CKSubscription, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(text_of(error)),
                None => Ok(()),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the subscription is valid; the block is Send.
        unsafe { self.database.saveSubscription_completionHandler(&subscription, &block) };
    }
}

/// How a subscription tells the device about a record.
#[derive(Clone, Copy, Debug)]
pub enum Push<'a> {
    /// A background push on every creation and change.
    Silent,
    /// A visible notification on creation, its title and text taken from the record's string fields of these names.
    Alert {
        /// The field holding the title.
        title: &'a str,
        /// The field holding the text.
        body: &'a str,
        /// The notification category whose buttons it shows, registered by the app.
        category: Option<&'a str>,
        /// The record's fields the push carries, which [`fields_of_push`] reads.
        keys: &'a [&'a str],
    },
}

/// The text and number fields a query subscription's push carries, as its `keys` named them.
pub fn fields_of_push(user_info: &NSDictionary<AnyObject, AnyObject>) -> Fields {
    // SAFETY: a push's userInfo is the dictionary the method expects; it returns nil for others.
    let Some(notification) = (unsafe { CKNotification::notificationFromRemoteNotificationDictionary(user_info) })
    else {
        return Vec::new();
    };
    let Ok(query) = notification.downcast::<CKQueryNotification>() else {
        return Vec::new();
    };
    // SAFETY: the notification is owned here and not shared.
    let Some(fields) = (unsafe { query.recordFields() }) else {
        return Vec::new();
    };
    let (keys, values) = fields.to_vecs();
    keys.into_iter()
        .zip(values)
        .filter_map(|(key, value)| {
            let value = if let Some(text) = value.downcast_ref::<NSString>() {
                Value::Text(text.to_string())
            } else {
                Value::Number(value.downcast_ref::<NSNumber>()?.as_f64())
            };
            Some((key.to_string(), value))
        })
        .collect()
}

/// The record name a CloudKit push's `userInfo` is about, `None` for pushes of other kinds than a query subscription's.
pub fn record_of_push(user_info: &NSDictionary<AnyObject, AnyObject>) -> Option<String> {
    // SAFETY: a push's userInfo is the dictionary the method expects; it returns nil for others.
    let notification = unsafe { CKNotification::notificationFromRemoteNotificationDictionary(user_info) }?;
    let query = notification.downcast::<CKQueryNotification>().ok()?;
    // SAFETY: the notification is owned here and not shared.
    let id = unsafe { query.recordID() }?;
    // SAFETY: the id is owned here and not shared.
    Some(unsafe { id.recordName() }.to_string())
}

/// An operation held back until CloudKit's wait has passed, on a thread of its own.
struct Held(Retained<CKDatabaseOperation>);

// SAFETY: the operation is fully configured and nothing else refers to it until it is added, and CloudKit takes
// operations from any thread.
unsafe impl Send for Held {}

/// Notes on `gate` how a request ended: with `error`, or through when it is `None`.
fn note(gate: &Gate, error: Option<&NSError>) {
    gate.ended(error.map(failure_of), Instant::now());
}

/// How long `error`, or the worst error of the items of a partial failure, asks to wait.
fn failure_of(error: &NSError) -> Failure {
    // SAFETY: CKErrorDomain is an immutable constant CloudKit exports.
    if *error.domain() != *unsafe { CKErrorDomain } {
        return Failure::Other;
    }
    let after = |error: &NSError| {
        // SAFETY: CKErrorRetryAfterKey is an immutable constant CloudKit exports.
        let key = unsafe { CKErrorRetryAfterKey };
        let after = error.userInfo().objectForKey(key)?;
        after.downcast_ref::<NSNumber>().map(NSNumber::as_f64)
    };
    let mut failure = Failure::of(error.code(), after(error));
    if error.code() == PARTIAL_FAILURE {
        // SAFETY: CKPartialErrorsByItemIDKey is an immutable constant CloudKit exports.
        let key = unsafe { CKPartialErrorsByItemIDKey };
        let items = error.userInfo().objectForKey(key);
        let items = items
            .as_deref()
            .and_then(|items| items.downcast_ref::<NSDictionary<AnyObject, AnyObject>>());
        for item in items.map(|items| items.allValues()).iter().flatten() {
            if let Some(item) = item.downcast_ref::<NSError>() {
                failure = failure.or(Failure::of(item.code(), after(item)));
            }
        }
    }
    failure
}

/// At the default quality macOS treats an operation as discretionary and holds it back for up to a minute.
fn promptly(operation: &CKOperation) {
    // SAFETY: the configuration is fresh and the operation not running yet.
    unsafe {
        let configuration = CKOperationConfiguration::new();
        configuration.setQualityOfService(NSQualityOfService::UserInitiated);
        operation.setConfiguration(Some(&configuration));
    }
}

fn record_id(name: &str) -> Retained<CKRecordID> {
    // SAFETY: the name is a valid NSString; the id is freshly allocated.
    unsafe { CKRecordID::initWithRecordName(CKRecordID::alloc(), &NSString::from_str(name)) }
}

fn set(record: &CKRecord, key: &str, value: &Value) {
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
    }
}

fn fields_of(record: &CKRecord, keys: &[String]) -> Fields {
    let keys: Vec<String> = if keys.is_empty() {
        // SAFETY: the record is CloudKit's answer and only read here.
        unsafe { record.allKeys() }.iter().map(|key| key.to_string()).collect()
    } else {
        keys.to_vec()
    };
    keys.into_iter()
        .filter_map(|key| {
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

fn is_missing(error: &NSError) -> bool {
    // SAFETY: CKErrorDomain is an immutable constant CloudKit exports.
    let domain = unsafe { CKErrorDomain };
    error.code() == UNKNOWN_ITEM && *error.domain() == *domain
}

fn text_of(error: &NSError) -> String {
    describe(&error.localizedDescription().to_string(), error.code())
}
