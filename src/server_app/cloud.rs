//! The server app's iCloud (docs/phase-22.md, E288): the CloudKit container and the push registration of the iPhone
//! bridge (`bridge`), and whether iCloud can be used, which the server's status reports. With
//! `IDE_SERVER_CLOUD_PROBE=1` it proves the signature: it saves a record, reads it back, subscribes to its type and
//! logs every push (S12 in docs/manual-tests.md).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use ide_cloud::{Account, Cloud, Push, Value};
use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSData, NSDictionary, NSError, NSObjectProtocol};

const PROBE_VAR: &str = "IDE_SERVER_CLOUD_PROBE";
const PROBE_TYPE: &str = "ServerProbe";
/// Where a probe stores a development web auth token for a Linux server (R128 in docs/phase-22.md), if set.
const PROBE_TOKEN_VAR: &str = "IDE_SERVER_CLOUD_PROBE_TOKEN";

/// Whether this server can use iCloud.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Availability {
    /// The bundle carries no profile, as in a selftest or a build with the local certificate; CloudKit stays shut.
    #[default]
    NotEntitled,
    /// The account's state has not come back yet.
    Checking,
    Available,
    /// Signed out, restricted or not reachable, in CloudKit's words.
    Unavailable(String),
}

/// What the server knows of iCloud and push at the moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CloudStatus {
    pub(crate) icloud: Availability,
    /// The APNs device token in hex, once macOS handed it over.
    pub(crate) device_token: Option<String>,
    /// How many pushes arrived since launch.
    pub(crate) pushes: u64,
}

impl CloudStatus {
    /// The status as the server's status reply carries it.
    pub(crate) fn info(&self) -> ide_wire::CloudInfo {
        ide_wire::CloudInfo {
            available: self.icloud == Availability::Available,
            reason: match &self.icloud {
                Availability::Unavailable(why) => Some(why.clone()),
                _ => None,
            },
            push_registered: self.device_token.is_some(),
            pushes: self.pushes,
        }
    }
}

/// The server's iCloud: the container's private database when entitled, and its status for any thread to read.
#[derive(Clone)]
pub(crate) struct ServerCloud {
    cloud: Option<Cloud>,
    status: Arc<Mutex<CloudStatus>>,
    probe: bool,
    pushed: Arc<Mutex<Option<PushWatcher>>>,
}

type PushWatcher = Box<dyn Fn() + Send + Sync>;

impl ServerCloud {
    /// Opens the container when the bundle is entitled and starts asking for the account's state.
    pub(crate) fn new() -> ServerCloud {
        let cloud = ide_ui_companion::entitled().then(|| Cloud::new(ide_product::ICLOUD_CONTAINER));
        let icloud = if cloud.is_some() {
            Availability::Checking
        } else {
            Availability::NotEntitled
        };
        let this = ServerCloud {
            cloud,
            status: Arc::new(Mutex::new(CloudStatus {
                icloud,
                ..CloudStatus::default()
            })),
            probe: std::env::var_os(PROBE_VAR).is_some(),
            pushed: Arc::default(),
        };
        this.check_account();
        this
    }

    /// The private database for the iPhone bridge, `None` without the entitlements.
    pub(crate) fn cloud(&self) -> Option<&Cloud> {
        self.cloud.as_ref()
    }

    /// What the server's status reply reports of iCloud and push.
    pub(crate) fn status(&self) -> CloudStatus {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Calls `watcher` for every push, as the iPhone bridge reads the commands at once.
    pub(crate) fn on_push(&self, watcher: impl Fn() + Send + Sync + 'static) {
        *self.pushed.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(watcher));
    }

    fn update(&self, change: impl FnOnce(&mut CloudStatus)) {
        change(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// Asks CloudKit for the account's state.
    fn check_account(&self) {
        let Some(cloud) = &self.cloud else {
            return;
        };
        let this = self.clone();
        cloud.account(move |account| {
            let icloud = match account {
                Ok(Account::Available) => Availability::Available,
                Ok(other) => Availability::Unavailable(format!("{other:?}")),
                Err(why) => Availability::Unavailable(why),
            };
            this.log(&format!("iCloud {icloud:?}"));
            this.update(|status| status.icloud = icloud);
        });
    }

    /// Becomes the app's delegate and registers for pushes; the caller keeps the delegate, which NSApplication holds
    /// weakly.
    pub(crate) fn register(&self, mtm: MainThreadMarker) -> Option<Retained<PushDelegate>> {
        self.cloud.as_ref()?;
        let delegate = PushDelegate::new(mtm, self.clone());
        let app = NSApplication::sharedApplication(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        app.registerForRemoteNotifications();
        if self.probe {
            self.probe();
        }
        Some(delegate)
    }

    fn log(&self, line: &str) {
        if self.probe {
            eprintln!("server probe: {line}");
        }
    }

    /// Saves a record, reads it back and then subscribes to its type, which CloudKit only knows once a record exists.
    fn probe(&self) {
        let Some(cloud) = self.cloud().cloned() else {
            return;
        };
        let sent = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let name = format!("probe-{sent:.0}");
        let (key, this, reader) = (name.clone(), self.clone(), cloud.clone());
        cloud.save(PROBE_TYPE, &key, &[("sent", Value::Number(sent))], move |saved| {
            this.log(&format!("saved {name}: {saved:?}"));
            if saved.is_err() {
                return;
            }
            let (wanted, subscriber) = (name.clone(), reader.clone());
            reader.fetch(&wanted, &["sent"], move |found| {
                let back = matches!(&found, Ok(Some(fields)) if fields.iter().any(|(key, _)| key == "sent"));
                this.log(&format!("read back {name}: {}", if back { "ok" } else { "missing" }));
                let logger = this.clone();
                let fetcher = subscriber.clone();
                subscriber.subscribe("server-probe", PROBE_TYPE, Push::Silent, move |done| {
                    logger.log(&format!("subscribed to {PROBE_TYPE}: {done:?}"));
                    logger.fetch_web_token(&fetcher);
                });
            });
        });
    }

    /// Fetches a web auth token into the file `PROBE_TOKEN_VAR` names, as a Mac pairs a Linux server.
    fn fetch_web_token(&self, cloud: &Cloud) {
        let Some(path) = std::env::var_os(PROBE_TOKEN_VAR) else {
            return;
        };
        let environment = ide_cloud_web::Environment::Development;
        let this = self.clone();
        cloud.fetch_web_auth_token(&ide_cloud_web::api_token(environment), move |fetched| {
            let stored = fetched.and_then(|token| {
                ide_cloud_web::TokenFile::new(&path)
                    .pair(environment, &token)
                    .map_err(|why| why.to_string())
            });
            this.log(&format!("web auth token: {stored:?}"));
        });
    }

    fn registered(&self, token: &[u8]) {
        let hex: String = token.iter().map(|byte| format!("{byte:02x}")).collect();
        self.log(&format!("push token {hex}"));
        self.update(|status| status.device_token = Some(hex));
    }

    fn received(&self, record: Option<String>) {
        self.update(|status| status.pushes += 1);
        if let Some(watcher) = self.pushed.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            watcher();
        }
        let status = self.status();
        self.log(&format!(
            "push {} for {}, {:?}, token {}",
            status.pushes,
            record.as_deref().unwrap_or("no record"),
            status.icloud,
            if status.device_token.is_some() {
                "kept"
            } else {
                "missing"
            }
        ));
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `PushDelegate` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerPushDelegate"]
    #[ivars = ServerCloud]
    pub(crate) struct PushDelegate;

    unsafe impl NSObjectProtocol for PushDelegate {}

    unsafe impl NSApplicationDelegate for PushDelegate {
        #[unsafe(method(application:didRegisterForRemoteNotificationsWithDeviceToken:))]
        fn registered_for_pushes(&self, _app: &NSApplication, token: &NSData) {
            guarded((), || self.ivars().registered(&token.to_vec()));
        }

        #[unsafe(method(application:didFailToRegisterForRemoteNotificationsWithError:))]
        fn failed_to_register_for_pushes(&self, _app: &NSApplication, error: &NSError) {
            guarded((), || {
                self.ivars()
                    .log(&format!("push registration failed: {}", error.localizedDescription()));
                ide_core::diag::report("registering the server for pushes", error.localizedDescription());
            });
        }

        #[unsafe(method(application:didReceiveRemoteNotification:))]
        fn received_push(&self, _app: &NSApplication, user_info: &NSDictionary<AnyObject, AnyObject>) {
            guarded((), || self.ivars().received(ide_cloud::record_of_push(user_info)));
        }
    }
);

impl PushDelegate {
    fn new(mtm: MainThreadMarker, cloud: ServerCloud) -> Retained<PushDelegate> {
        let this = PushDelegate::alloc(mtm).set_ivars(cloud);
        // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// The iCloud of a server whose bundle carries no profile.
    fn unentitled() -> ServerCloud {
        ServerCloud {
            cloud: None,
            status: Arc::default(),
            probe: false,
            pushed: Arc::default(),
        }
    }

    #[test]
    fn the_status_reply_says_why_icloud_cannot_be_used() {
        let status = CloudStatus {
            icloud: Availability::Unavailable("NoAccount".into()),
            device_token: None,
            pushes: 2,
        };
        let info = status.info();
        assert!(!info.available);
        assert_eq!(info.reason.as_deref(), Some("NoAccount"));
        assert!(!info.push_registered);
        assert_eq!(info.pushes, 2);
        let ready = CloudStatus {
            icloud: Availability::Available,
            device_token: Some("ab".into()),
            pushes: 0,
        }
        .info();
        assert!(ready.available && ready.push_registered);
        assert_eq!(ready.reason, None);
        assert_eq!(CloudStatus::default().info().reason, None, "not entitled is no failure");
    }

    #[test]
    fn a_server_without_a_profile_keeps_cloudkit_shut() {
        let cloud = unentitled();
        cloud.check_account();
        cloud.probe();
        assert!(cloud.cloud().is_none());
        assert_eq!(cloud.status().icloud, Availability::NotEntitled);
    }

    #[test]
    fn the_push_token_is_kept_in_hex() {
        let cloud = unentitled();
        cloud.registered(&[0x0a, 0xff, 0x00]);
        assert_eq!(cloud.status().device_token.as_deref(), Some("0aff00"));
    }

    #[test]
    fn every_push_is_counted_and_wakes_the_bridge() {
        let cloud = ServerCloud {
            probe: true,
            ..unentitled()
        };
        cloud.received(None);
        assert_eq!(
            cloud.status().pushes,
            1,
            "a push before the bridge watches is counted too"
        );
        let woken = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&woken);
        cloud.on_push(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        cloud.received(Some("record-1".into()));
        cloud.clone().received(None);
        assert_eq!(cloud.status().pushes, 3);
        assert_eq!(woken.load(Ordering::SeqCst), 2);
    }
}
