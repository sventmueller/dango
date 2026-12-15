//! Query subscriptions and the pushes they send.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_cloud_kit::{
    CKNotification, CKNotificationInfo, CKQueryNotification, CKQuerySubscription, CKQuerySubscriptionOptions,
    CKSubscription,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSPredicate, NSString};

use super::Cloud;
use super::run::{Held, SendBlock, Unstarted, error_of, is_missing};
use crate::{CloudError, Fields, Once, Value};

impl Cloud {
    /// Subscribes with id `id` to records of type `kind`; saving an existing id replaces that subscription.
    pub fn subscribe(
        &self,
        id: &str,
        kind: &str,
        push: Push<'_>,
        done: impl FnOnce(Result<(), CloudError>) + Send + 'static,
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
        let block: SendBlock<dyn Fn(*mut CKSubscription, *mut NSError)> =
            SendBlock::new(move |_: *mut CKSubscription, error: *mut NSError| {
                // SAFETY: CloudKit passes nil or an error that stays valid for the call.
                let error = unsafe { error.as_ref() };
                cloud.finished(error);
                let result = match error {
                    Some(error) => Err(error_of(error)),
                    None => Ok(()),
                };
                if let Some(done) = done.take() {
                    done(result);
                }
            });
        self.submit(Held::SaveSubscription(
            Unstarted(Retained::into_super(subscription)),
            block,
        ));
    }

    /// Deletes the subscription with id `id`; deleting one that does not exist succeeds.
    pub fn unsubscribe(&self, id: &str, done: impl FnOnce(Result<(), CloudError>) + Send + 'static) {
        let (cloud, done) = (self.clone(), Once::new(done));
        let block: SendBlock<dyn Fn(*mut NSString, *mut NSError)> =
            SendBlock::new(move |_: *mut NSString, error: *mut NSError| {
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
            });
        self.submit(Held::DeleteSubscription(Unstarted(NSString::from_str(id)), block));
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

#[cfg(test)]
mod tests {
    use std::ptr::null_mut;

    use objc2_foundation::NSDictionary;

    use super::*;
    use crate::UNKNOWN_ITEM;
    use crate::cloud::tests::{cloud, error, failed, held, ptr, waiting};

    type Saved = SendBlock<dyn Fn(*mut CKSubscription, *mut NSError)>;

    fn strings(array: Option<Retained<NSArray<NSString>>>) -> Vec<String> {
        array
            .iter()
            .flat_map(|array| array.iter())
            .map(|key| key.to_string())
            .collect()
    }

    /// The query subscription and its block that the one request since the last look saves.
    fn saved(cloud: &Cloud) -> (Retained<CKQuerySubscription>, Saved) {
        let Held::SaveSubscription(Unstarted(subscription), block) = held(cloud) else {
            panic!("a subscription is saved");
        };
        let subscription = (subscription.downcast::<CKQuerySubscription>())
            .unwrap_or_else(|_| panic!("a query subscription is saved"));
        (subscription, block)
    }

    fn dictionary(keys: &[&str], objects: &[&AnyObject]) -> Retained<NSDictionary<NSString, AnyObject>> {
        let keys: Vec<Retained<NSString>> = keys.iter().map(|key| NSString::from_str(key)).collect();
        let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
        NSDictionary::from_slices(&keys, objects)
    }

    /// The `userInfo` of a CloudKit push whose `ck` payload holds `kind` with `payload`.
    fn push(kind: &str, payload: &AnyObject) -> Retained<NSDictionary<AnyObject, AnyObject>> {
        let (id, version, container) = (
            NSString::from_str("n1"),
            NSNumber::new_i32(2),
            NSString::from_str("iCloud.test"),
        );
        let ck = dictionary(&[kind, "nid", "ce", "cid"], &[payload, &id, &version, &container]);
        let info = dictionary(&["ck"], &[&ck]);
        // SAFETY: a dictionary with string keys is one with object keys.
        unsafe { Retained::cast_unchecked(info) }
    }

    /// A query subscription's push about record `rid` of the default zone carrying `fields`, if any.
    fn query_push(
        rid: Option<&str>,
        fields: Option<&NSDictionary<NSString, AnyObject>>,
    ) -> Retained<NSDictionary<AnyObject, AnyObject>> {
        let (sid, fires, database) = (NSString::from_str("sub"), NSNumber::new_i32(1), NSNumber::new_i32(1));
        let (zone, owner) = (NSString::from_str("_defaultZone"), NSString::from_str("_defaultOwner"));
        let mut keys = vec!["sid", "fo", "dbs", "zid", "zoid"];
        let mut objects: Vec<&AnyObject> = vec![&sid, &fires, &database, &zone, &owner];
        let rid = rid.map(NSString::from_str);
        if let Some(rid) = &rid {
            keys.push("rid");
            objects.push(rid);
        }
        if let Some(fields) = fields {
            keys.push("af");
            objects.push(fields);
        }
        push("qry", &dictionary(&keys, &objects))
    }

    #[test]
    fn a_silent_subscription_wakes_the_device_on_every_creation_and_change() {
        let cloud = cloud();
        let (done, result) = waiting();
        cloud.subscribe("sub", "Note", Push::Silent, done);
        let (subscription, block) = saved(&cloud);
        // SAFETY: the subscription is only read.
        let (options, kind, id, info) = unsafe {
            (
                subscription.querySubscriptionOptions(),
                subscription.recordType(),
                subscription.subscriptionID(),
                subscription.notificationInfo().expect("notification info"),
            )
        };
        assert_eq!(
            options,
            CKQuerySubscriptionOptions::FiresOnRecordCreation | CKQuerySubscriptionOptions::FiresOnRecordUpdate
        );
        assert_eq!(
            (kind.to_string(), id.to_string()),
            ("Note".to_owned(), "sub".to_owned())
        );
        // SAFETY: the info is only read.
        unsafe {
            assert!(info.shouldSendContentAvailable());
            assert!(info.titleLocalizationArgs().is_none());
            assert!(info.soundName().is_none());
        }
        block.call((null_mut(), null_mut()));
        assert_eq!(result.try_recv(), Ok(Ok(())));
        assert_eq!(cloud.stats().control.operations, 1);
    }

    #[test]
    fn an_alert_subscription_shows_the_named_fields_on_creation() {
        let cloud = cloud();
        let (done, result) = waiting();
        let alert = Push::Alert {
            title: "title",
            body: "body",
            category: Some("reply"),
            keys: &["title", "body"],
        };
        cloud.subscribe("sub", "Note", alert, done);
        let (subscription, block) = saved(&cloud);
        // SAFETY: the subscription and its info are only read.
        unsafe {
            assert_eq!(
                subscription.querySubscriptionOptions(),
                CKQuerySubscriptionOptions::FiresOnRecordCreation
            );
            let info = subscription.notificationInfo().expect("notification info");
            assert_eq!(strings(info.titleLocalizationArgs()), ["title"]);
            assert_eq!(strings(info.alertLocalizationArgs()), ["body"]);
            assert_eq!(
                info.titleLocalizationKey().map(|key| key.to_string()).as_deref(),
                Some("%1$@")
            );
            assert_eq!(
                info.alertLocalizationKey().map(|key| key.to_string()).as_deref(),
                Some("%1$@")
            );
            assert_eq!(
                info.soundName().map(|name| name.to_string()).as_deref(),
                Some("default")
            );
            assert_eq!(info.category().map(|name| name.to_string()).as_deref(), Some("reply"));
            assert_eq!(strings(info.desiredKeys()), ["title", "body"]);
            assert!(info.shouldSendContentAvailable());
        }
        let refused = error(9, "Not authenticated");
        block.call((null_mut(), ptr(&*refused)));
        assert_eq!(result.try_recv(), Ok(Err(failed(9, "Not authenticated"))));
    }

    #[test]
    fn an_alert_without_category_or_keys_names_neither() {
        let cloud = cloud();
        let (done, _result) = waiting();
        let alert = Push::Alert {
            title: "title",
            body: "body",
            category: None,
            keys: &[],
        };
        cloud.subscribe("sub", "Note", alert, done);
        let (subscription, _) = saved(&cloud);
        // SAFETY: the subscription and its info are only read.
        unsafe {
            let info = subscription.notificationInfo().expect("notification info");
            assert!(info.category().is_none());
            assert!(info.desiredKeys().is_none());
        }
    }

    #[test]
    fn unsubscribing_from_a_missing_subscription_succeeds_and_other_failures_do_not() {
        let cases = [
            (Some(error(UNKNOWN_ITEM, "Subscription not found")), Ok(())),
            (Some(error(9, "Not authenticated")), Err(failed(9, "Not authenticated"))),
            (None, Ok(())),
        ];
        let cloud = cloud();
        for (error, expected) in cases {
            let (done, result) = waiting();
            cloud.unsubscribe("sub", done);
            let Held::DeleteSubscription(Unstarted(id), block) = held(&cloud) else {
                panic!("a subscription is deleted");
            };
            assert_eq!(id.to_string(), "sub");
            block.call((null_mut(), error.as_deref().map_or(null_mut(), ptr)));
            assert_eq!(result.try_recv(), Ok(expected));
        }
    }

    #[test]
    fn a_query_push_names_its_record_and_carries_its_fields() {
        let (title, count) = (NSString::from_str("Hello"), NSNumber::new_f64(2.0));
        let fields = dictionary(&["title", "count"], &[&title, &count]);
        let info = query_push(Some("rec7"), Some(&fields));
        assert_eq!(record_of_push(&info).as_deref(), Some("rec7"));
        let mut fields = fields_of_push(&info);
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            fields,
            vec![
                ("count".to_owned(), Value::Number(2.0)),
                ("title".to_owned(), Value::Text("Hello".to_owned()))
            ]
        );
    }

    #[test]
    fn a_query_push_without_record_or_fields_names_and_carries_nothing() {
        let info = query_push(None, None);
        assert_eq!(record_of_push(&info), None);
        assert!(fields_of_push(&info).is_empty());
    }

    #[test]
    fn pushes_of_other_kinds_name_no_record() {
        let empty = NSDictionary::<AnyObject, AnyObject>::new();
        assert_eq!(record_of_push(&empty), None);
        assert!(fields_of_push(&empty).is_empty());
        let (database, id) = (NSNumber::new_i32(1), NSString::from_str("db"));
        let changed = push("met", &dictionary(&["dbs", "sid"], &[&database, &id]));
        assert_eq!(record_of_push(&changed), None);
        assert!(fields_of_push(&changed).is_empty());
    }
}
