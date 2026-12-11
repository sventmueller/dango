//! Query subscriptions and the pushes they send.

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_cloud_kit::{
    CKNotification, CKNotificationInfo, CKQueryNotification, CKQuerySubscription, CKQuerySubscriptionOptions,
    CKSubscription,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSPredicate, NSString};

use super::Cloud;
use super::run::{Held, is_missing, text_of};
use crate::{Fields, Once, Value};

impl Cloud {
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
        let (cloud, done) = (self.clone(), Once::new(done));
        let block: RcBlock<dyn Fn(*mut CKSubscription, *mut NSError)> =
            RcBlock::new(move |_: *mut CKSubscription, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                cloud.finished(error);
                let result = match error {
                    Some(error) => Err(text_of(error)),
                    None => Ok(()),
                };
                if let Some(done) = done.take() {
                    done(result);
                }
            });
        self.submit(Held::SaveSubscription(Retained::into_super(subscription), block));
    }

    /// Deletes the subscription with id `id`; deleting one that does not exist succeeds.
    pub fn unsubscribe(&self, id: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let (cloud, done) = (self.clone(), Once::new(done));
        let block: RcBlock<dyn Fn(*mut NSString, *mut NSError)> =
            RcBlock::new(move |_: *mut NSString, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                cloud.finished(error);
                let result = match error {
                    Some(error) if is_missing(error) => Ok(()),
                    Some(error) => Err(text_of(error)),
                    None => Ok(()),
                };
                if let Some(done) = done.take() {
                    done(result);
                }
            });
        self.submit(Held::DeleteSubscription(NSString::from_str(id), block));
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
