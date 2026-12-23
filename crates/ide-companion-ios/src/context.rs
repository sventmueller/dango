//! What the app keeps for its whole run: the iCloud container, the Macs' reachability and the outbox. The application
//! delegate inherits it from [`Keeper`], so every module reaches it through the running application.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;

use ide_cloud::Cloud;
use ide_companion::{ALIVE_FRESH_MS, Abilities};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_ui_kit::{UIApplication, UIDevice, UIResponder};

use crate::clock::local;
use crate::outbox::Store;
use crate::push_wait::PushWait;
use crate::reach::Reach;
use crate::watched_threads::Watching;

pub(crate) struct Context {
    pub(crate) cloud: OnceCell<Cloud>,
    /// Counts the times the app came to the front or left it, so that only the latest round writes the presence.
    pub(crate) rounds: Cell<u64>,
    reach: Reach,
    /// The background push being handled, whose reads [`push_hold`] joins while its notifications are posted.
    pub(crate) push: RefCell<Option<Arc<PushWait>>>,
    abilities: RefCell<Abilities>,
    pub(crate) watching: RefCell<Watching>,
    outbox: Store,
}

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and `Keeper` does not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionKeeper"]
    #[ivars = Context]
    pub(crate) struct Keeper;

    impl Keeper {
        /// UIKit makes the delegate itself, so its ivars are set here rather than by a constructor.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(Context {
                cloud: OnceCell::new(),
                rounds: Cell::new(0),
                reach: Reach::default(),
                push: RefCell::new(None),
                abilities: RefCell::default(),
                watching: RefCell::default(),
                outbox: Store::default(),
            });
            // SAFETY: `init` is UIResponder's designated initializer and the ivars are set.
            unsafe { msg_send![super(this), init] }
        }
    }
);

/// Runs `f` with what the app keeps; `None` where no application runs yet.
pub(crate) fn with_context<T>(mtm: MainThreadMarker, f: impl FnOnce(&Context) -> Option<T>) -> Option<T> {
    // SAFETY: the delegate is read on the main thread, which `mtm` proves.
    let delegate = unsafe { UIApplication::sharedApplication(mtm).delegate() }?;
    let delegate: &AnyObject = delegate.as_ref();
    f(delegate.downcast_ref::<Keeper>()?.ivars())
}

/// The app was launched with argument `flag`.
pub(crate) fn launched_with(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}

/// The container's database, once the app has finished launching.
pub(crate) fn with_cloud(mtm: MainThreadMarker, f: impl FnOnce(&Cloud)) {
    with_context(mtm, |c| c.cloud.get().map(f));
}

/// What is known about the Macs' reachability.
pub(crate) fn with_reach<T>(mtm: MainThreadMarker, f: impl FnOnce(&Reach) -> T) -> Option<T> {
    with_context(mtm, |c| Some(f(&c.reach)))
}

/// The outbox and its deliverer.
pub(crate) fn with_outbox<T>(mtm: MainThreadMarker, f: impl FnOnce(&Store) -> T) -> Option<T> {
    with_context(mtm, |c| Some(f(&c.outbox)))
}

/// Whether Dango answers on the Mac of `prefix`: `None` while that is not known yet, else `Some` with whether it does
/// and when it last did, if ever.
pub(crate) fn reachable(mtm: MainThreadMarker, prefix: &str) -> Option<(bool, Option<f64>)> {
    with_reach(mtm, |reach| {
        if !reach.known.get() {
            return None;
        }
        let last = reach.seen.borrow().get(prefix).copied();
        Some((last.is_some_and(|at| local() - at < ALIVE_FRESH_MS), last))
    })
    .flatten()
}

/// The background push being handled, which the read or write about to start keeps from reporting done; `None`
/// outside a push.
pub(crate) fn push_hold() -> Option<Arc<PushWait>> {
    let mtm = MainThreadMarker::new()?;
    with_context(mtm, |c| c.push.borrow().clone()).inspect(|wait| wait.joined())
}

/// Notes what the active Macs can.
pub(crate) fn set_abilities(mtm: MainThreadMarker, abilities: Abilities) {
    with_context(mtm, |c| {
        *c.abilities.borrow_mut() = abilities;
        Some(())
    });
}

/// Who sends a command: the iPhone's presence record, when known, and what the active Macs can.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sender {
    pub(crate) device: Option<String>,
    pub(crate) abilities: Abilities,
}

/// Who sends a command from this iPhone: its presence record and what the Macs read.
pub(crate) fn sender(mtm: MainThreadMarker) -> Sender {
    Sender {
        device: device(mtm),
        abilities: with_context(mtm, |c| Some(c.abilities.borrow().clone())).unwrap_or_default(),
    }
}

/// This iPhone's id for the app's vendor, which names its presence record.
fn device(mtm: MainThreadMarker) -> Option<String> {
    UIDevice::currentDevice(mtm)
        .identifierForVendor()
        .map(|device| device.UUIDString().to_string())
}
