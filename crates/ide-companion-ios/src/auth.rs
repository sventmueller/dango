//! Confirming with Face ID, Touch ID or the device code that the owner of the iPhone lets a server run a project's code
//! (docs/phase-25.md, E388).

use std::sync::Mutex;

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::NSError;
use objc2_local_authentication::{LAContext, LAPolicy};

use crate::appearance::{guarded, ns};

/// The codes of `LAError` for an evaluation the owner or the system called off, which needs no explanation.
const CANCELLED: [isize; 3] = [-2, -4, -9];

/// Why the owner did not confirm.
pub(crate) enum Unconfirmed {
    /// The owner or the system called the confirmation off, which needs no explanation.
    CalledOff,
    /// The iPhone cannot confirm, as without a code, or the confirmation failed, in the system's words.
    Failed(String),
}

type Confirmed = Box<dyn FnOnce(MainThreadMarker, Result<(), Unconfirmed>)>;
/// The context, which has to live until it answers, and who learns the answer.
type Waiting = Mutex<Option<MainThreadBound<(Retained<LAContext>, Confirmed)>>>;

/// Asks the owner to confirm `reason`, which iOS shows after the app's name; `done` runs on the main thread with why
/// it was not confirmed.
pub(crate) fn confirm(
    mtm: MainThreadMarker,
    reason: &str,
    done: impl FnOnce(MainThreadMarker, Result<(), Unconfirmed>) + 'static,
) {
    // SAFETY: `new` makes a fresh context, which no other code uses.
    let context = unsafe { LAContext::new() };
    let policy = LAPolicy::DeviceOwnerAuthentication;
    // SAFETY: the context asks the system whether the device has a code; nothing else holds it.
    if let Err(error) = unsafe { context.canEvaluatePolicy_error(policy) } {
        return done(mtm, Err(Unconfirmed::Failed(error.localizedDescription().to_string())));
    }
    let waiting: Waiting = Mutex::new(Some(MainThreadBound::new(
        (context.clone(), Box::new(done) as Confirmed),
        mtm,
    )));
    let reply = RcBlock::new(move |confirmed: Bool, error: *mut NSError| {
        let why = (!confirmed.as_bool()).then(|| {
            // SAFETY: LocalAuthentication passes a valid error or none with a refusal.
            let error = unsafe { error.as_ref() };
            error
                .filter(|error| !CANCELLED.contains(&error.code()))
                .map_or(Unconfirmed::CalledOff, |error| {
                    Unconfirmed::Failed(error.localizedDescription().to_string())
                })
        });
        let Some(waiting) = waiting.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (context, done) = waiting.into_inner(mtm);
            guarded((), || done(mtm, why.map_or(Ok(()), Err)));
            drop(context);
        });
    });
    // SAFETY: the reply only moves what it holds to the main thread, so it may run on the queue LocalAuthentication
    // calls it on; the reason is not empty.
    unsafe { context.evaluatePolicy_localizedReason_reply(policy, &ns(reason), &reply) };
}
