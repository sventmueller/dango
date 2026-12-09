use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_cloud_kit::{
    CKAccountStatus, CKContainer, CKDatabase, CKErrorDomain, CKModifyRecordsOperation, CKNotification,
    CKNotificationInfo, CKOperation, CKOperationConfiguration, CKQuery, CKQueryCursor, CKQueryNotification,
    CKQueryOperation, CKQuerySubscription, CKQuerySubscriptionOptions, CKRecord, CKRecordID, CKRecordSavePolicy,
    CKRecordValue, CKSubscription,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSPredicate, NSQualityOfService, NSString};

use crate::{Account, Fields, Once, UNKNOWN_ITEM, Value, describe};

/// The private database of one CloudKit container.
#[derive(Debug)]
pub struct Cloud {
    container: Retained<CKContainer>,
    database: Retained<CKDatabase>,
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
        Cloud { container, database }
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
        let id = record_id(name);
        // SAFETY: type and id are valid; the record is freshly allocated.
        let record =
            unsafe { CKRecord::initWithRecordType_recordID(CKRecord::alloc(), &NSString::from_str(kind), &id) };
        for (key, value) in fields {
            set(&record, key, value);
        }
        let records = NSArray::from_retained_slice(&[record]);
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
        let block = RcBlock::new(
            move |_: *mut NSArray<CKRecord>, _: *mut NSArray<CKRecordID>, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let result = match unsafe { error.as_ref() } {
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
        // SAFETY: the operation is configured and added once.
        unsafe { self.database.addOperation(&operation) };
    }

    /// The fields `keys` of record `name`, all of them when `keys` is empty, or `None` when there is no such record.
    /// Fields of other types than number and text are left out.
    pub fn fetch(&self, name: &str, keys: &[&str], done: impl FnOnce(Result<Option<Fields>, String>) + Send + 'static) {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
        let done = Once::new(done);
        let block = RcBlock::new(move |record: *mut CKRecord, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or objects that stay valid for the call.
            let (record, error) = unsafe { (record.as_ref(), error.as_ref()) };
            let result = match (record, error) {
                (_, Some(error)) if is_missing(error) => Ok(None),
                (_, Some(error)) => Err(text_of(error)),
                (Some(record), None) => Ok(Some(fields_of(record, &keys))),
                (None, None) => Ok(None),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the id is valid; the block is Send.
        unsafe {
            self.database
                .fetchRecordWithID_completionHandler(&record_id(name), &block)
        };
    }

    /// Every record of type `kind` in the default zone by name, with their fields `keys` as [`Cloud::fetch`] reads them.
    /// The type's record names must be queryable in the container's schema.
    pub fn query(
        &self,
        kind: &str,
        keys: &[&str],
        done: impl FnOnce(Result<Vec<(String, Fields)>, String>) + Send + 'static,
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
                    found.push((name, fields_of(record, &keys)));
                }
            })
        };
        let done = Once::new(done);
        let finish = RcBlock::new(move |_: *mut CKQueryCursor, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or an error that stays valid for the call.
            let result = match unsafe { error.as_ref() } {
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
        // SAFETY: the operation is configured and added once.
        unsafe { self.database.addOperation(&operation) };
    }

    /// Subscribes with id `id` to the creation and change of records of type `kind`: `silent` pushes wake the app in the
    /// background, otherwise the push shows `alert`. Saving an existing id replaces that subscription.
    pub fn subscribe(
        &self,
        id: &str,
        kind: &str,
        silent: bool,
        alert: &str,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        let predicate = NSPredicate::predicateWithValue(true);
        // SAFETY: type, predicate and id are valid; the subscription is freshly allocated.
        let subscription = unsafe {
            CKQuerySubscription::initWithRecordType_predicate_subscriptionID_options(
                CKQuerySubscription::alloc(),
                &NSString::from_str(kind),
                &predicate,
                &NSString::from_str(id),
                CKQuerySubscriptionOptions::FiresOnRecordCreation | CKQuerySubscriptionOptions::FiresOnRecordUpdate,
            )
        };
        // SAFETY: a fresh notification info that only this function touches.
        let info = unsafe { CKNotificationInfo::new() };
        // SAFETY: as above, the info is not shared yet.
        unsafe { info.setShouldSendContentAvailable(silent) };
        if !silent {
            // SAFETY: as above, the info is not shared yet.
            unsafe { info.setAlertBody(Some(&NSString::from_str(alert))) };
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
    object
        .downcast_ref::<NSNumber>()
        .map(|number| Value::Number(number.as_f64()))
}

fn is_missing(error: &NSError) -> bool {
    // SAFETY: CKErrorDomain is an immutable constant CloudKit exports.
    let domain = unsafe { CKErrorDomain };
    error.code() == UNKNOWN_ITEM && *error.domain() == *domain
}

fn text_of(error: &NSError) -> String {
    describe(&error.localizedDescription().to_string(), error.code())
}
