//! Requests on their way to the database: queued by priority, started as [`Scheduler`] lets them, and their ends noted.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_cloud_kit::{
    CKContainer, CKDatabase, CKDatabaseOperation, CKErrorDomain, CKErrorRetryAfterKey, CKOperation,
    CKOperationConfiguration, CKPartialErrorsByItemIDKey, CKSubscription,
};
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSQualityOfService, NSString};

use crate::gate::Failure;
use crate::schedule::{Pump, Scheduler};
use crate::seal::Sealing;
use crate::{Counts, PARTIAL_FAILURE, Priority, Stats, UNKNOWN_ITEM, describe};

/// What the handles of one database share.
pub(super) struct Shared {
    pub(super) container: Retained<CKContainer>,
    pub(super) database: Retained<CKDatabase>,
    pub(super) sealing: Sealing,
    lanes: Mutex<Lanes>,
    /// Wakes the timer thread when a request came that may go sooner than it planned.
    wake: Condvar,
}

struct Lanes {
    scheduler: Scheduler<Held>,
    /// A thread waits for the next request that waits for time.
    timer: bool,
}

/// A request queued until the scheduler lets it go.
pub(super) enum Held {
    Operation(Retained<CKDatabaseOperation>),
    SaveSubscription(
        Retained<CKSubscription>,
        RcBlock<dyn Fn(*mut CKSubscription, *mut NSError)>,
    ),
    DeleteSubscription(Retained<NSString>, RcBlock<dyn Fn(*mut NSString, *mut NSError)>),
}

// SAFETY: a held request is fully configured and nothing else refers to it until it starts, CloudKit takes requests
// from any thread, and the blocks only capture what is Send.
unsafe impl Send for Held {}

impl Held {
    fn start(self, database: &CKDatabase) {
        match self {
            // SAFETY: the operation is configured and added once.
            Held::Operation(operation) => unsafe { database.addOperation(&operation) },
            // SAFETY: the subscription is valid and the block Send.
            Held::SaveSubscription(subscription, block) => unsafe {
                database.saveSubscription_completionHandler(&subscription, &block);
            },
            // SAFETY: the id is valid and the block Send.
            Held::DeleteSubscription(id, block) => unsafe {
                database.deleteSubscriptionWithID_completionHandler(&id, &block);
            },
        }
    }
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("container", &self.container)
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl Shared {
    pub(super) fn new(container: Retained<CKContainer>, database: Retained<CKDatabase>) -> Shared {
        Shared {
            container,
            database,
            sealing: Sealing::default(),
            lanes: Mutex::new(Lanes {
                scheduler: Scheduler::new(Instant::now()),
                timer: false,
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues `request` with `priority` and starts what may go.
    pub(super) fn submit(self: &Arc<Self>, priority: Priority, request: Held) {
        let mut lanes = self.lock();
        lanes.scheduler.push(priority, request, Instant::now());
        self.pump(lanes);
    }

    /// Frees the slot of a request of `priority` that ended with `error`, and starts what may go now.
    pub(super) fn finished(self: &Arc<Self>, priority: Priority, error: Option<&NSError>) {
        let failure = error.map(failure_of);
        let mut lanes = self.lock();
        lanes.scheduler.finished(priority, failure, Instant::now());
        self.pump(lanes);
    }

    pub(super) fn count(&self, priority: Priority, count: impl FnOnce(&mut Counts)) {
        count(self.lock().scheduler.counts(priority));
    }

    pub(super) fn stats(&self) -> Stats {
        self.lock().scheduler.stats()
    }

    /// Starts the requests that may go now and makes sure a thread wakes for those that wait for time.
    fn pump(self: &Arc<Self>, mut lanes: MutexGuard<'_, Lanes>) {
        let Pump { mut ready, wait } = lanes.scheduler.pump(Instant::now());
        if wait.is_some() {
            if lanes.timer {
                self.wake.notify_one();
            } else {
                lanes.timer = true;
                let shared = Arc::clone(self);
                let started = std::thread::Builder::new()
                    .name("ide-cloud-wait".to_owned())
                    .spawn(move || shared.tick());
                if let Err(why) = started {
                    eprintln!("ide-cloud: no thread to hold requests back: {why}");
                    lanes.timer = false;
                    ready.extend(lanes.scheduler.release_all(Instant::now()));
                }
            }
        }
        drop(lanes);
        for request in ready {
            request.start(&self.database);
        }
    }

    /// Starts waiting requests as their time comes, until none waits for time any more.
    fn tick(&self) {
        let mut lanes = self.lock();
        loop {
            let Pump { ready, wait } = lanes.scheduler.pump(Instant::now());
            if !ready.is_empty() {
                drop(lanes);
                for request in ready {
                    request.start(&self.database);
                }
                lanes = self.lock();
                continue;
            }
            let Some(wait) = wait else {
                lanes.timer = false;
                return;
            };
            lanes = self
                .wake
                .wait_timeout(lanes, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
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
    for item in partial_errors(error) {
        failure = failure.or(Failure::of(item.code(), after(&item)));
    }
    failure
}

/// The errors of the items of a partial failure, none for other errors.
pub(super) fn partial_errors(error: &NSError) -> Vec<Retained<NSError>> {
    if error.code() != PARTIAL_FAILURE {
        return Vec::new();
    }
    // SAFETY: CKPartialErrorsByItemIDKey is an immutable constant CloudKit exports.
    let key = unsafe { CKPartialErrorsByItemIDKey };
    let items = error.userInfo().objectForKey(key);
    let items = items
        .as_deref()
        .and_then(|items| items.downcast_ref::<NSDictionary<objc2::runtime::AnyObject, objc2::runtime::AnyObject>>());
    (items.map(|items| items.allValues()).iter().flatten())
        .filter_map(|item| item.downcast::<NSError>().ok())
        .collect()
}

/// At the default quality macOS treats an operation as discretionary and holds it back for up to a minute.
pub(super) fn promptly(operation: &CKOperation) {
    // SAFETY: the configuration is fresh and the operation not running yet.
    unsafe {
        let configuration = CKOperationConfiguration::new();
        configuration.setQualityOfService(NSQualityOfService::UserInitiated);
        operation.setConfiguration(Some(&configuration));
    }
}

pub(super) fn is_missing(error: &NSError) -> bool {
    // SAFETY: CKErrorDomain is an immutable constant CloudKit exports.
    let domain = unsafe { CKErrorDomain };
    error.code() == UNKNOWN_ITEM && *error.domain() == *domain
}

pub(super) fn text_of(error: &NSError) -> String {
    describe(&error.localizedDescription().to_string(), error.code())
}
