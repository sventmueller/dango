//! Requests on their way to the database: queued by priority, started as [`Scheduler`] lets them, and their ends noted.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use block2::{Block, IntoBlock, RcBlock};
use objc2::encode::{EncodeArgument, EncodeArguments, EncodeReturn};
use objc2::rc::{Retained, autoreleasepool};
use objc2_cloud_kit::{
    CKAccountStatus, CKContainer, CKDatabase, CKDatabaseOperation, CKErrorDomain, CKErrorRetryAfterKey, CKOperation,
    CKOperationConfiguration, CKPartialErrorsByItemIDKey, CKRecordID, CKSubscription,
};
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSQualityOfService, NSString};

use crate::gate::Failure;
use crate::schedule::{Pump, Scheduler};
use crate::seal::Sealing;
use crate::{Cause, CloudError, Counts, PARTIAL_FAILURE, Priority, Stats, UNKNOWN_ITEM};

/// What the handles of one database share.
pub(super) struct Shared {
    target: Target,
    pub(super) sealing: Sealing,
    lanes: Mutex<Lanes>,
    /// Wakes the timer thread when a request came that may go sooner than it planned.
    wake: Condvar,
}

/// Where the requests the scheduler lets go start.
enum Target {
    CloudKit {
        container: Retained<CKContainer>,
        database: Retained<CKDatabase>,
    },
    /// Requests kept for a test to answer by hand, since a test binary has no entitlements to open a container with.
    #[cfg(test)]
    Kept(Mutex<Vec<Held>>),
}

struct Lanes {
    scheduler: Scheduler<Held>,
    /// A thread waits for the next request that waits for time.
    timer: bool,
}

/// A request queued until the scheduler lets it go.
pub(super) enum Held {
    Operation(Unstarted<CKDatabaseOperation>),
    SaveSubscription(
        Unstarted<CKSubscription>,
        SendBlock<dyn Fn(*mut CKSubscription, *mut NSError)>,
    ),
    DeleteSubscription(Unstarted<NSString>, SendBlock<dyn Fn(*mut NSString, *mut NSError)>),
}

/// An object of a request that nothing but the request refers to until it starts.
pub(super) struct Unstarted<T: ?Sized>(pub(super) Retained<T>);

// SAFETY: only the request refers to the object until CloudKit takes it, which it does from any thread.
unsafe impl<T: ?Sized> Send for Unstarted<T> {}

/// A block for CloudKit, which calls it on a queue of its own, so only a closure that is `Send` makes one.
pub(super) struct SendBlock<F: ?Sized>(RcBlock<F>);

impl<F: ?Sized> SendBlock<F> {
    pub(super) fn new<A, R, C>(closure: C) -> Self
    where
        A: EncodeArguments,
        R: EncodeReturn,
        C: IntoBlock<'static, A, R, Dyn = F> + Send + 'static,
    {
        SendBlock(RcBlock::new(closure))
    }
}

impl<F: ?Sized> std::ops::Deref for SendBlock<F> {
    type Target = Block<F>;

    fn deref(&self) -> &Block<F> {
        &self.0
    }
}

// SAFETY: the constructor takes only closures that are Send, and the block runtime counts references atomically.
unsafe impl<F: ?Sized> Send for SendBlock<F> {}

/// A completion block that hands `done` its first argument and the error CloudKit passes, if any.
pub(super) fn completion<A: EncodeArgument + 'static>(
    done: impl Fn(A, Option<&NSError>) + Send + 'static,
) -> SendBlock<dyn Fn(A, *mut NSError)> {
    SendBlock::new(move |first: A, error: *mut NSError| {
        // SAFETY: CloudKit passes nil or an error that stays valid for the call, which the borrow does not outlive.
        done(first, unsafe { error.as_ref() });
    })
}

impl Held {
    fn start(self, database: &CKDatabase) {
        match self {
            Held::Operation(operation) => database.addOperation(&operation.0),
            // SAFETY: the subscription is valid and the block Send.
            Held::SaveSubscription(subscription, block) => unsafe {
                database.saveSubscription_completionHandler(&subscription.0, &block);
            },
            // SAFETY: the id is valid and the block Send.
            Held::DeleteSubscription(id, block) => unsafe {
                database.deleteSubscriptionWithID_completionHandler(&id.0, &block);
            },
        }
    }
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut f = f.debug_struct("Shared");
        match &self.target {
            Target::CloudKit { container, database } => {
                f.field("container", container).field("database", database);
            }
            #[cfg(test)]
            Target::Kept(_) => {}
        }
        f.finish_non_exhaustive()
    }
}

impl Shared {
    pub(super) fn new(container: Retained<CKContainer>, database: Retained<CKDatabase>) -> Shared {
        Shared::with(Target::CloudKit { container, database })
    }

    /// A database whose requests wait in [`Shared::take_kept`] instead of going to CloudKit.
    #[cfg(test)]
    pub(super) fn kept() -> Shared {
        Shared::with(Target::Kept(Mutex::new(Vec::new())))
    }

    /// The requests the scheduler let go so far, in the order they went.
    #[cfg(test)]
    pub(super) fn take_kept(&self) -> Vec<Held> {
        match &self.target {
            Target::Kept(kept) => std::mem::take(&mut *kept.lock().unwrap_or_else(PoisonError::into_inner)),
            Target::CloudKit { .. } => Vec::new(),
        }
    }

    fn with(target: Target) -> Shared {
        Shared {
            target,
            sealing: Sealing::default(),
            lanes: Mutex::new(Lanes {
                scheduler: Scheduler::new(Instant::now()),
                timer: false,
            }),
            wake: Condvar::new(),
        }
    }

    /// Asks for the state of the iCloud account; without a container, in tests, it cannot be determined.
    pub(super) fn account_status(&self, block: &SendBlock<dyn Fn(CKAccountStatus, *mut NSError)>) {
        match &self.target {
            // SAFETY: the block is Send, as the method requires.
            Target::CloudKit { container, .. } => unsafe { container.accountStatusWithCompletionHandler(block) },
            #[cfg(test)]
            Target::Kept(_) => block.call((CKAccountStatus::CouldNotDetermine, std::ptr::null_mut())),
        }
    }

    /// Asks for the id of the account's user record; without a container, in tests, there is none.
    pub(super) fn user_record(&self, block: &SendBlock<dyn Fn(*mut CKRecordID, *mut NSError)>) {
        match &self.target {
            // SAFETY: the block is Send, as the method requires.
            Target::CloudKit { container, .. } => unsafe { container.fetchUserRecordIDWithCompletionHandler(block) },
            #[cfg(test)]
            Target::Kept(_) => block.call((std::ptr::null_mut(), std::ptr::null_mut())),
        }
    }

    fn start(&self, request: Held) {
        match &self.target {
            Target::CloudKit { database, .. } => autoreleasepool(|_| request.start(database)),
            #[cfg(test)]
            Target::Kept(kept) => kept.lock().unwrap_or_else(PoisonError::into_inner).push(request),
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
            self.start(request);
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
                    self.start(request);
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
    if !is_cloudkit(error) {
        return Failure::Other;
    }
    let mut failure = Failure::of(error.code(), retry_after(error));
    for item in partial_errors(error) {
        failure = failure.or(Failure::of(item.code(), retry_after(&item)));
    }
    failure
}

/// The seconds `error` asks to wait before the next request, if it says.
fn retry_after(error: &NSError) -> Option<f64> {
    // SAFETY: CKErrorRetryAfterKey is an immutable constant CloudKit exports.
    let key = unsafe { CKErrorRetryAfterKey };
    let after = error.userInfo().objectForKey(key)?;
    after.downcast_ref::<NSNumber>().map(NSNumber::as_f64)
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

/// Whether `error` comes from CloudKit's own domain.
fn is_cloudkit(error: &NSError) -> bool {
    // SAFETY: CKErrorDomain is an immutable constant CloudKit exports.
    *error.domain() == *unsafe { CKErrorDomain }
}

pub(super) fn is_missing(error: &NSError) -> bool {
    error.code() == UNKNOWN_ITEM && is_cloudkit(error)
}

/// `error` as the `done` closures receive it; a partial failure is told by the item whose cause matters most, as the
/// failure itself names none.
pub(super) fn error_of(error: &NSError) -> CloudError {
    let items = partial_errors(error).into_iter().map(|item| single_error_of(&item));
    let worst = items
        .filter(|item| item.cause() != Cause::Other)
        .max_by_key(|item| item.cause().weight());
    worst.unwrap_or_else(|| single_error_of(error))
}

fn single_error_of(error: &NSError) -> CloudError {
    let (code, description) = (error.code(), error.localizedDescription().to_string());
    if is_cloudkit(error) {
        let waits = retry_after(error).and_then(|seconds| std::time::Duration::try_from_secs_f64(seconds).ok());
        match waits.and_then(|wait| u64::try_from(wait.as_millis()).ok()) {
            Some(milliseconds) => CloudError::RetryAfter {
                code,
                description,
                milliseconds,
            },
            None => CloudError::CloudKit { code, description },
        }
    } else {
        CloudError::Other {
            domain: error.domain().to_string(),
            code,
            description,
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2::AnyThread;
    use objc2_cloud_kit::CKFetchRecordsOperation;
    use objc2_foundation::NSArray;

    use super::*;
    use crate::cloud::fields::record_id;
    use crate::cloud::tests::{busy, error, partial};

    #[test]
    fn only_cloudkit_errors_hold_requests_back() {
        let foreign = NSError::new(7, &NSString::from_str("NSURLErrorDomain"));
        assert_eq!(failure_of(&foreign), Failure::Other);
        assert_eq!(failure_of(&busy(3.0)), Failure::Busy(Some(3.0)));
        assert_eq!(failure_of(&error(3, "offline")), Failure::Offline(None));
        assert_eq!(failure_of(&error(14, "changed")), Failure::Other);
    }

    #[test]
    fn a_partial_failure_waits_as_long_as_its_worst_item() {
        let (short, long, other) = (busy(2.0), busy(5.0), error(14, "changed"));
        let failure = partial(&[("a", &short), ("b", &long), ("c", &other)]);
        assert_eq!(failure_of(&failure), Failure::Busy(Some(5.0)));
    }

    #[test]
    fn only_a_partial_failure_has_errors_of_its_items() {
        let item = error(UNKNOWN_ITEM, "missing");
        assert_eq!(partial_errors(&partial(&[("a", &item), ("b", &item)])).len(), 2);
        assert!(
            partial_errors(&error(PARTIAL_FAILURE, "partial")).is_empty(),
            "no items given"
        );
        assert!(partial_errors(&item).is_empty());
    }

    #[test]
    fn a_record_is_missing_only_by_cloudkits_word() {
        assert!(is_missing(&error(UNKNOWN_ITEM, "missing")));
        assert!(!is_missing(&error(12, "invalid")));
        assert!(!is_missing(&NSError::new(
            UNKNOWN_ITEM,
            &NSString::from_str("NSURLErrorDomain")
        )));
        assert_eq!(
            error_of(&error(UNKNOWN_ITEM, "Record not found")),
            CloudError::CloudKit {
                code: UNKNOWN_ITEM,
                description: "Record not found".into()
            }
        );
        let foreign = NSError::new(7, &NSString::from_str("NSURLErrorDomain"));
        assert!(
            matches!(error_of(&foreign), CloudError::Other { domain, code: 7, .. } if domain == "NSURLErrorDomain")
        );
    }

    #[test]
    fn an_error_keeps_its_wait_and_a_partial_failure_names_the_item_that_matters() {
        assert_eq!(
            error_of(&busy(3.0)),
            CloudError::RetryAfter {
                code: 7,
                description: "busy".into(),
                milliseconds: 3000
            }
        );
        assert_eq!(
            error_of(&busy(3.0)).cause(),
            Cause::Throttled { retry_after: Some(3.0) }
        );
        let (missing, full) = (error(UNKNOWN_ITEM, "missing"), error(25, "quota"));
        let failure = partial(&[("a", &missing), ("b", &full), ("c", &busy(1.0))]);
        assert_eq!(error_of(&failure).cause(), Cause::QuotaFull);
        assert_eq!(error_of(&failure).description(), "quota");
        let unknown = partial(&[("a", &missing)]);
        assert_eq!(
            error_of(&unknown).code(),
            PARTIAL_FAILURE,
            "no item tells more than the failure"
        );
        assert_eq!(error_of(&error(9, "signed out")).cause(), Cause::NoAccount);
    }

    #[test]
    fn requests_go_at_the_quality_a_user_waits_for() {
        let ids = NSArray::from_retained_slice(&[record_id("a")]);
        let operation = CKFetchRecordsOperation::initWithRecordIDs(CKFetchRecordsOperation::alloc(), &ids);
        promptly(&operation);
        // SAFETY: the operation is only read.
        let quality = unsafe { operation.configuration().qualityOfService() };
        assert_eq!(quality, NSQualityOfService::UserInitiated);
    }
}
