//! The Software Factory in the server (docs/phase-22.md, stage 4, E289, E301): the runtime of `ide_leitstand` on the
//! main thread, which the hub's connections never block, with a host that keeps every folder a client attached, so
//! closing a window pauses no order. The Mac's server app and the Linux server start it with their own services and,
//! where the machine tells it, a watch of its sleep.

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_agent_host::notify::{Notice, Notifier};
use ide_factory::OrderId;
use ide_leitstand::wire::{Call, Event, Served};
use ide_leitstand::{Leitstand, MainBound, MainThread, Services};
use ide_session::SessionId;

use crate::hub::Hub;

mod companion;

/// Calls what it is given on the main thread with true when the machine goes to sleep and false when it woke up, for
/// as long as what it returns is kept.
pub type SleepWatch = Box<dyn Fn(Box<dyn Fn(bool)>) -> Box<dyn Any>>;

/// The runtime with what the server keeps for its clients.
pub struct ServerFactory {
    leitstand: Leitstand,
    served: Served,
    hub: Arc<Hub>,
    notifier: Arc<dyn Notifier>,
    /// The folders a client attached since the server started, and those it kept from before; their orders run whether
    /// a window shows them or not.
    attached: RefCell<BTreeSet<PathBuf>>,
    sleep: Option<SleepWatch>,
}

/// Starts the factory on the main thread with `services` and installs it in `hub`; the server keeps what this returns.
pub fn start(
    hub: &Arc<Hub>,
    notifier: Arc<dyn Notifier>,
    services: Arc<dyn Services>,
    sleep: Option<SleepWatch>,
    mtm: MainThread,
) -> Rc<ServerFactory> {
    let factory = Rc::new(ServerFactory {
        leitstand: Leitstand::default(),
        served: Served::default(),
        hub: Arc::clone(hub),
        notifier,
        attached: RefCell::default(),
        sleep,
    });
    let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(&factory) as Weak<ServerFactory>;
    factory.leitstand.bind(host, services, mtm);
    let events = Arc::clone(hub);
    factory.leitstand.listen(move |root| {
        tell(&events, &Event::Changed(root.to_path_buf()));
        crate::bridge::wake(&events);
    });
    let port = Port(Arc::new(MainBound::new(Rc::downgrade(&factory), mtm)));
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
struct Port(Arc<MainBound<Weak<ServerFactory>>>);

impl super::Factory for Port {
    fn call(&self, client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        let Ok(call) = serde_json::from_str::<Call>(&call) else {
            return answer(None);
        };
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let Some(mtm) = MainThread::new() else {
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
        call: super::OrderCall,
        answer: Box<dyn FnOnce(Option<super::OrderAnswer>) + Send>,
    ) {
        companion::answer(Arc::clone(&self.0), root, call, answer);
    }

    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let running = MainThread::new()
                .and_then(|mtm| factory.get(mtm).upgrade())
                .map(|factory| factory.running())
                .unwrap_or_default();
            answer(running);
        });
    }

    fn running_in(&self, root: PathBuf, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let running = MainThread::new()
                .and_then(|mtm| factory.get(mtm).upgrade())
                .map(|factory| factory.leitstand.running_in(&root))
                .unwrap_or_default();
            answer(running);
        });
    }

    fn client_left(&self, client: u64) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let Some(mtm) = MainThread::new() else { return };
            if let Some(factory) = factory.get(mtm).upgrade() {
                factory.served.client_left(&factory.leitstand, client);
            }
        });
    }
}

impl ServerFactory {
    /// The names of the running orders, which ending the server stops.
    pub fn running(&self) -> Vec<String> {
        self.leitstand.running()
    }

    /// Stops the orders' work and writes their logs, as the server ends.
    pub fn quit(&self) {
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
        match &self.sleep {
            Some(watch) => watch(changed),
            None => Box::new(()),
        }
    }
}

#[cfg(test)]
mod tests;
