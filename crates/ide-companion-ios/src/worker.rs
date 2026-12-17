//! Work that waits on the network or the disk, on a thread of its own; where the system has no thread left, Dispatch's
//! pool takes it, so whoever waits for its callback always gets it (E421).

use std::sync::{Arc, Mutex};

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};

/// Runs `work` on a new thread named `name`, or on a Dispatch queue where no thread starts.
pub(crate) fn run(name: &str, work: impl FnOnce() + Send + 'static) {
    // The closure is dropped with a failed spawn, so the work waits in a slot both sides can reach.
    let slot = Arc::new(Mutex::new(Some(work)));
    let theirs = Arc::clone(&slot);
    let spawned = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        if let Some(work) = theirs.lock().ok().and_then(|mut slot| slot.take()) {
            work();
        }
    });
    if let Err(error) = spawned {
        eprintln!("companion: no thread for {name}, Dispatch runs it: {error}");
        if let Some(work) = slot.lock().ok().and_then(|mut slot| slot.take()) {
            DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility)).exec_async(work);
        }
    }
}
