//! The Software Factory in the server (docs/phase-22.md, stage 4, E289, E301): the runtime of `ide_leitstand` on the
//! main thread, which the hub's connections never block, with a host that keeps every folder a client attached, so
//! closing a window pauses no order. The Mac's server app and the Linux server start it with their own services and,
//! where the machine tells it, a watch of its sleep.

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_agent_host::notify::{Notice, Notifier};
use ide_factory::OrderId;
use ide_leitstand::wire::{Call, Event, Served};
use ide_leitstand::{Leitstand, MainBound, MainThread, Services};
use ide_session::{HandleReply, Reply, SessionId};
use ide_wire::{Content, FACTORY_SESSIONS};

use crate::Host;

mod companion;

/// Calls what it is given on the main thread with true when the machine goes to sleep and false when it woke up, for
/// as long as what it returns is kept.
pub type SleepWatch = Box<dyn Fn(Box<dyn Fn(bool)>) -> Box<dyn Any>>;

/// The runtime with what the server keeps for its clients.
pub struct ServerFactory {
    leitstand: Leitstand,
    served: Served,
    hub: Arc<dyn Host>,
    notifier: Arc<dyn Notifier>,
    /// The folders a client attached since the server started, and those it kept from before; their orders run whether
    /// a window shows them or not.
    attached: RefCell<BTreeSet<PathBuf>>,
    sleep: Option<SleepWatch>,
}

/// Starts the factory on the main thread with `services` and installs it in `hub`; the server keeps what this returns.
pub fn start<H: Host>(
    hub: &Arc<H>,
    notifier: Arc<dyn Notifier>,
    services: Arc<dyn Services>,
    sleep: Option<SleepWatch>,
    mtm: MainThread,
) -> Rc<ServerFactory> {
    start_with(Arc::clone(hub) as Arc<dyn Host>, notifier, services, sleep, mtm)
}

pub(crate) fn start_with(
    hub: Arc<dyn Host>,
    notifier: Arc<dyn Notifier>,
    services: Arc<dyn Services>,
    sleep: Option<SleepWatch>,
    mtm: MainThread,
) -> Rc<ServerFactory> {
    let factory = Rc::new(ServerFactory {
        leitstand: Leitstand::default(),
        served: Served::default(),
        hub: Arc::clone(&hub),
        notifier,
        attached: RefCell::default(),
        sleep,
    });
    let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(&factory) as Weak<ServerFactory>;
    factory.leitstand.bind(host, services, FACTORY_SESSIONS, mtm);
    let events = Arc::clone(&hub);
    factory.leitstand.listen(move |root| {
        events.factory_event(&Event::Changed(root.to_path_buf()));
        events.wake_companion();
    });
    let port = Port(Arc::new(MainBound::new(Rc::downgrade(&factory), mtm)));
    hub.set_factory(Arc::new(port));
    attach_kept(&factory);
    factory
}

/// Attaches the folders the server kept from before it started, so their orders run and show without the app; only
/// those the trust file still trusts.
fn attach_kept(factory: &ServerFactory) {
    let trust = ide_project::TrustStore::open();
    for root in factory.hub.order_folders() {
        if trust.is_trusted(&root) {
            factory.attached.borrow_mut().insert(root.clone());
            factory.served.answer(factory, Call::Attach(root));
        }
    }
}

/// The factory as the hub's connections reach it: every call hops to the main thread, where the runtime lives.
struct Port(Arc<MainBound<Weak<ServerFactory>>>);

impl crate::Factory for Port {
    fn call(&self, call: Call, answer: crate::Answer) {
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
            let done = Box::new(move |value| answer(written(Content::of(&value))));
            factory.served.answer_later(&*factory, call, done);
        });
    }

    fn session(&self, client: u64, id: u64, call: crate::OnSession, answer: crate::Answer) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let factory = MainThread::new().and_then(|mtm| factory.get(mtm).upgrade());
            match factory {
                Some(factory) => factory.on_session(client, id, call, answer),
                None => answer(None),
            }
        });
    }

    fn orders(
        &self,
        root: PathBuf,
        call: crate::OrderCall,
        answer: Box<dyn FnOnce(Option<crate::OrderAnswer>) + Send>,
    ) {
        companion::answer(Arc::clone(&self.0), root, call, answer);
    }

    // Without the runtime, which goes as the server ends, no order runs.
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

    fn running_or_open(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        let factory = Arc::clone(&self.0);
        ide_core::main_thread::main_soon(move || {
            let running = MainThread::new()
                .and_then(|mtm| factory.get(mtm).upgrade())
                .map(|factory| {
                    let mut names = factory.running();
                    names.extend(factory.leitstand.open_with(&ide_factory::routing::Agent::Codex));
                    names.sort();
                    names.dedup();
                    names
                })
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

/// An answer as it crosses to a client; `None`, which the client takes for no answer, where it could not be written.
fn written<E: Display>(answer: Result<Content, E>) -> Option<Content> {
    match answer {
        Ok(content) => Some(content),
        Err(error) => {
            ide_core::diag::report("writing the factory's answer to a client", error);
            None
        }
    }
}

impl ServerFactory {
    /// The names of the running orders, which ending the server stops.
    pub fn running(&self) -> Vec<String> {
        self.leitstand.running()
    }

    fn on_session(&self, client: u64, id: u64, call: crate::OnSession, answer: crate::Answer) {
        let (served, leitstand) = (&self.served, &self.leitstand);
        match call {
            crate::OnSession::Command(command, by) => {
                let answered = |reply: Option<Reply>| answer(reply.and_then(|reply| written(Content::of(&reply))));
                match command.on_handle(served.kind(leitstand, id)) {
                    Some(call) => {
                        let done = move |reply: Option<HandleReply>| answered(reply.map(HandleReply::applied));
                        served.handle(leitstand, id, call, Box::new(done));
                    }
                    None => answered(served.command(leitstand, (client, &by), id, *command)),
                }
            }
            crate::OnSession::Handle(call) => {
                let done =
                    move |reply: Option<HandleReply>| answer(reply.and_then(|reply| written(Content::of(&reply))));
                served.handle(leitstand, id, *call, Box::new(done));
            }
            crate::OnSession::End => {
                served.end(leitstand, id);
                answer(written(Content::of(&())));
            }
        }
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
        self.hub.factory_event(&Event::Activity(root.to_path_buf()));
    }

    fn notify(&self, root: &Path, order: &OrderId, title: String, body: &str) {
        if self.hub.has_mac_client() {
            let event = Event::Notify {
                root: root.to_path_buf(),
                order: order.clone(),
                title,
                body: body.to_string(),
            };
            return self.hub.factory_event(&event);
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
        self.hub.broadcast(&ide_wire::Event::SessionFed { id: id.get() });
    }

    fn draft_started(&self, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
        let event = Event::DraftStarted {
            root: root.to_path_buf(),
            draft: draft.to_string(),
            outcome,
        };
        self.hub.factory_event(&event);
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
