//! The clients connected to the server, whoever answers for them: whom an event reaches, and which of them a question
//! goes to.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_wire::{ClientInfo, Content, Event};

use crate::origin::Origin;

/// Who hears a client's answer, `None` when none came.
pub(crate) type Heard = Box<dyn FnOnce(Option<Content>) + Send>;

/// One connected client.
pub(crate) trait Client: Send + Sync {
    /// Where the client comes from.
    fn origin(&self) -> &Origin;

    /// Who the client is, once its handshake succeeded.
    fn info(&self) -> Option<ClientInfo>;

    /// Whether the client shows windows the server takes for the user's: it names them, and it comes from where the
    /// user's own computer does (E468).
    fn has_windows(&self) -> bool;

    /// Sends `event` once the handshake succeeded, where the client takes such events.
    fn send_event(&self, event: Event);

    /// Asks the client the question `call` of `addon` and hands its answer to `heard`, `None` when none came within
    /// `wait`.
    fn ask(&self, addon: &str, call: Content, wait: Duration, heard: Heard);
}

/// The connected clients by the number each got as it came.
pub(crate) struct Clients {
    connected: Mutex<HashMap<u64, Arc<dyn Client>>>,
    next: AtomicU64,
}

impl Default for Clients {
    fn default() -> Clients {
        Clients {
            connected: Mutex::default(),
            next: AtomicU64::new(1),
        }
    }
}

impl Clients {
    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Arc<dyn Client>>> {
        self.connected.lock_ignoring_poison()
    }

    pub(crate) fn add(&self, client: Arc<dyn Client>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(id, client);
        id
    }

    pub(crate) fn remove(&self, id: u64) -> Option<Arc<dyn Client>> {
        self.lock().remove(&id)
    }

    /// Client `id`, while it is connected.
    pub(crate) fn get(&self, id: u64) -> Option<Arc<dyn Client>> {
        self.lock().get(&id).cloned()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// The clients that finished their handshake, in the order they came.
    pub(crate) fn infos(&self) -> Vec<ClientInfo> {
        let mut infos: Vec<(u64, ClientInfo)> = (self.lock().iter())
            .filter_map(|(id, client)| Some((*id, client.info()?)))
            .collect();
        infos.sort_by_key(|(id, _)| *id);
        infos.into_iter().map(|(_, info)| info).collect()
    }

    /// The clients that show the user's windows, the newest first.
    pub(crate) fn with_windows(&self) -> Vec<Arc<dyn Client>> {
        let mut macs: Vec<(u64, Arc<dyn Client>)> = (self.lock().iter())
            .filter(|(_, client)| client.has_windows())
            .map(|(id, client)| (*id, Arc::clone(client)))
            .collect();
        macs.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        macs.into_iter().map(|(_, client)| client).collect()
    }

    pub(crate) fn broadcast(&self, event: &Event) {
        let clients: Vec<Arc<dyn Client>> = self.lock().values().cloned().collect();
        for client in clients {
            client.send_event(event.clone());
        }
    }

    /// Tells every client that can `addon` its `event`.
    pub(crate) fn tell(&self, addon: &str, event: &impl serde::Serialize) {
        if let Some(event) = addon_event(addon, event) {
            self.broadcast(&event);
        }
    }

    /// [`Clients::tell`] for the clients that show the user's windows only.
    pub(crate) fn tell_windows(&self, addon: &str, event: &impl serde::Serialize) {
        let Some(event) = addon_event(addon, event) else {
            return;
        };
        for client in self.with_windows() {
            client.send_event(event.clone());
        }
    }

    /// Asks the clients that show the user's windows the question `call` of `addon`, the newest first, until one
    /// answers within `wait`; `None` when none did. Blocks, so never on a thread a client's answer needs.
    pub(crate) fn ask_windows(&self, addon: &str, call: &Content, wait: Duration) -> Option<Content> {
        (self.with_windows().iter()).find_map(|client| {
            let (tell, heard) = std::sync::mpsc::channel();
            let answered = Box::new(move |answer| {
                let _ = tell.send(answer);
            });
            client.ask(addon, call.clone(), wait, answered);
            heard.recv().ok().flatten()
        })
    }
}

/// The `event` of `addon` as it travels.
fn addon_event(addon: &str, event: &impl serde::Serialize) -> Option<Event> {
    match Content::of(event) {
        Ok(event) => Some(Event::Addon {
            addon: addon.to_owned(),
            event,
        }),
        Err(error) => {
            ide_core::diag::report("server", format!("an event of `{addon}` was not told: {error}"));
            None
        }
    }
}
