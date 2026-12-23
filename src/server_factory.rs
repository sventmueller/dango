//! The Software Factory in the server app (docs/phase-22.md, stage 4, E289): the server's runtime
//! (`ide_server::factory::runtime`) with what only the Mac has, its sleep and wake, and services that ask a Mac client
//! back for what only the client may read, as keys and tokens (R126).

use std::any::Any;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;

use block2::RcBlock;
use ide_agent_host::notify::Notifier;
use ide_server::Hub;
use ide_server::factory::runtime::ServerFactory;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};

#[path = "server_factory/services.rs"]
mod services;

/// Starts the factory on the main thread and installs it in `hub`; the server app keeps what this returns.
pub(crate) fn start(hub: &Arc<Hub>, notifier: Arc<dyn Notifier>, mtm: MainThreadMarker) -> Rc<ServerFactory> {
    let services = Arc::new(services::ServerServices::new(hub));
    ide_server::factory::runtime::start(hub, notifier, services, Some(Box::new(watch_sleep)), mtm)
}

/// Calls `changed` on the main thread with true when the Mac goes to sleep and false when it woke up, for as long as
/// what this returns is kept.
fn watch_sleep(changed: Box<dyn Fn(bool)>) -> Box<dyn Any> {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let queue = NSOperationQueue::mainQueue();
    let changed: Rc<dyn Fn(bool)> = changed.into();
    let mut observers = Vec::new();
    for (asleep, name) in [
        // SAFETY: The names are the framework's own constants, which live as long as the process.
        (true, unsafe { NSWorkspaceWillSleepNotification }),
        // SAFETY: The name is the framework's own constant, which lives as long as the process.
        (false, unsafe { NSWorkspaceDidWakeNotification }),
    ] {
        let changed = changed.clone();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            ide_core::main_thread::guarded((), || changed(asleep));
        });
        // SAFETY: The main queue runs the block on the main thread, where what it captures lives, and the token is
        // removed when the watch drops.
        let token =
            unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&queue), &block) };
        observers.push(token);
    }
    Box::new(SleepWatch(observers))
}

/// The observers of the Mac's sleep and wake, removed as it drops.
struct SleepWatch(Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>);

impl Drop for SleepWatch {
    fn drop(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for observer in self.0.drain(..) {
            // SAFETY: The token came from this center's block-based `addObserverForName` and is removed only here.
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}
