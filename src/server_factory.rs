//! The Software Factory in the server app (docs/phase-22.md, stage 4, E289): the runtime of `ide_leitstand` on the
//! server app's main thread, which the hub's connections never block, with a host that keeps every folder a client
//! attached, so closing a window pauses no order. Clients reach it through the hub's factory calls
//! (`ide_leitstand::wire`); what only the client may read, as keys and tokens (R126), the services ask a Mac client
//! back for (`services`).

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_agent_host::notify::{Notice, Notifier};
use ide_factory::OrderId;
use ide_leitstand::Leitstand;
use ide_leitstand::wire::{Call, Event, Served};
use ide_server::Hub;
use ide_session::SessionId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};

#[path = "server_factory/companion.rs"]
mod companion;
#[path = "server_factory/services.rs"]
mod services;

/// The runtime with what the server keeps for its clients.
pub(crate) struct ServerFactory {
    leitstand: Leitstand,
    served: Served,
    hub: Arc<Hub>,
    notifier: Arc<dyn Notifier>,
    /// The folders a client attached since the server started, and those it kept from before; their orders run whether
    /// a window shows them or not.
    attached: RefCell<BTreeSet<PathBuf>>,
}

/// Starts the factory on the main thread and installs it in `hub`; the server app keeps what this returns.
pub(crate) fn start(hub: &Arc<Hub>, notifier: Arc<dyn Notifier>, mtm: MainThreadMarker) -> Rc<ServerFactory> {
    let factory = Rc::new(ServerFactory {
        leitstand: Leitstand::default(),
        served: Served::default(),
        hub: Arc::clone(hub),
        notifier,
        attached: RefCell::default(),
    });
    let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(&factory) as Weak<ServerFactory>;
    factory
        .leitstand
        .bind(host, Arc::new(services::ServerServices::new(hub)), mtm);
    let events = Arc::clone(hub);
    factory.leitstand.listen(move |root| {
        tell(&events, &Event::Changed(root.to_path_buf()));
        ide_server::bridge::wake(&events);
    });
    let port = Port(Arc::new(MainThreadBound::new(Rc::downgrade(&factory), mtm)));
    hub.set_factory(Arc::new(port));
    attach_kept(&factory);
    factory
}

/// Attaches the folders the server kept from before it started, so their orders run and show without the app; only
/// those the trust file still trusts (E22).
fn attach_kept(factory: &ServerFactory) {
    let trust = ide_project::TrustStore::open();
    for root in factory.hub.order_folders() {
        if trust.is_trusted(&root) {
            factory.attached.borrow_mut().insert(root.clone());
            factory.served.answer(factory, 0, Call::Attach(root));
        }
    }
}

fn tell(hub: &Hub, event: &Event) {
    if let Ok(text) = serde_json::to_string(event) {
        hub.factory_event(text);
    }
}

/// The factory as the hub's connections reach it: every call hops to the main thread, where the runtime lives.
struct Port(Arc<MainThreadBound<Weak<ServerFactory>>>);

impl ide_server::factory::Factory for Port {
    fn call(&self, client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        let Ok(call) = serde_json::from_str::<Call>(&call) else {
            return answer(None);
        };
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                return answer(None);
            };
            let Some(factory) = factory.get(mtm).upgrade() else {
                return answer(None);
            };
            if let Call::Attach(root) = &call {
                factory.attached.borrow_mut().insert(root.clone());
            }
            if let Call::Handle(id, call) = call {
                let done = Box::new(move |value: serde_json::Value| answer(serde_json::to_string(&value).ok()));
                return factory.served.handle(&factory.leitstand, id, call, done);
            }
            let value = factory.served.answer(&*factory, client, call);
            answer(serde_json::to_string(&value).ok());
        });
    }

    fn orders(
        &self,
        root: PathBuf,
        call: ide_server::factory::OrderCall,
        answer: Box<dyn FnOnce(Option<ide_server::factory::OrderAnswer>) + Send>,
    ) {
        companion::answer(Arc::clone(&self.0), root, call, answer);
    }

    fn client_left(&self, client: u64) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(factory) = factory.get(mtm).upgrade() {
                factory.served.client_left(&factory.leitstand, client);
            }
        });
    }
}

impl ServerFactory {
    /// The names of the running orders, which ending the server stops.
    pub(crate) fn running(&self) -> Vec<String> {
        self.leitstand.running()
    }

    /// Stops the orders' work and writes their logs, as the server ends.
    pub(crate) fn quit(&self) {
        self.leitstand.quit(self).wait();
    }
}

impl ide_leitstand::Host for ServerFactory {
    fn leitstand(&self) -> &Leitstand {
        &self.leitstand
    }
}

impl ide_leitstand::WindowsHost for ServerFactory {
    fn shows(&self, root: &Path) -> bool {
        self.attached.borrow().contains(root)
    }

    fn refresh_activity(&self, root: &Path) {
        tell(&self.hub, &Event::Activity(root.to_path_buf()));
    }

    fn notify(&self, root: &Path, order: &OrderId, title: String, body: &str) {
        if self.hub.has_mac_client() {
            let event = Event::Notify {
                root: root.to_path_buf(),
                order: order.clone(),
                title,
                body: body.to_string(),
            };
            return tell(&self.hub, &event);
        }
        self.notifier.post(&Notice {
            key: format!("order-{order}"),
            title,
            body: body.to_string(),
        });
    }
}

impl ide_leitstand::ViewsHost for ServerFactory {
    fn session_fed(&self, id: SessionId) {
        tell(&self.hub, &Event::SessionFed(id.get()));
    }

    fn draft_started(&self, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
        let event = Event::DraftStarted {
            root: root.to_path_buf(),
            draft: draft.to_string(),
            outcome,
        };
        tell(&self.hub, &event);
    }
}

impl ide_leitstand::SleepHost for ServerFactory {
    fn watch_sleep(&self, changed: Box<dyn Fn(bool)>) -> Box<dyn Any> {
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

#[cfg(test)]
#[path = "server_factory/tests.rs"]
mod tests;
