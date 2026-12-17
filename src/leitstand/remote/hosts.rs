//! The Software Factory of a remote workspace in the server on its machine (E305): the app reaches that server over a
//! connection of its own, made off the main thread on first need, and the folder's paths cross it as they are there.
//! Each machine gets a slot, which keeps the AI tabs' numbers of its orders' sessions apart from every other server's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::path_map::PathMap;
use ide_leitstand::wire::{Call, Event};
use ide_server::Client;
use ide_session::SessionId;
use ide_ui_agent::Unreached;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::context::AppContext;
use crate::leitstand::Back;

/// Where the AI tabs' numbers of remote machines' order sessions begin, above the own server's.
const HOSTS_SESSIONS: u64 = super::FACTORY_SESSIONS + (1 << 46);
/// How many numbers each machine's order sessions get.
const SLOT_SIZE: u64 = 1 << 32;
/// How long a machine whose server did not answer is not asked again.
const MISSING_FOR: Duration = Duration::from_secs(60);

/// What is known of the server of one machine.
enum Host {
    Connecting,
    Connected(Arc<Client>),
    Missing(Instant),
}

/// The servers of the machines of remote workspaces, by the stand-ins folder of their connection.
#[derive(Default)]
pub(crate) struct Hosts {
    hosts: RefCell<HashMap<PathBuf, Host>>,
    /// The machines in the order they got their slot.
    slots: RefCell<Vec<PathBuf>>,
}

/// The factory of a remote workspace's machine: the connection to its server, the paths of the copy there and its
/// slot.
#[derive(Clone)]
pub(crate) struct There {
    pub(crate) client: Arc<Client>,
    pub(crate) map: PathMap,
    pub(crate) slot: u64,
}

/// Whether `root` is the copy of a remote workspace, whose orders run in the server of its machine.
pub(crate) fn is_remote(root: &Path) -> bool {
    ide_remote::registry::path_map(root).is_some()
}

/// Whether the remote workspace of the copy `root` may run orders there: its machine has the server and the user
/// let it run programs there (E209).
pub(crate) fn runs_orders(root: &Path) -> bool {
    ide_ui_remote::remote_of(root).is_some_and(|remote| remote.has_server() && remote.runs_there())
}

/// The tabs' number of the session `id` of the machine in `slot`.
pub(crate) fn session_of(slot: u64, id: u64) -> SessionId {
    SessionId::new(HOSTS_SESSIONS + slot * SLOT_SIZE + id)
}

/// The slot and the number there of the tabs' session `session`, when a remote machine runs it.
pub(crate) fn there_of(session: SessionId) -> Option<(u64, u64)> {
    let rest = session.get().checked_sub(HOSTS_SESSIONS)?;
    (session.get() < ide_wire::SERVER_SESSIONS).then_some((rest / SLOT_SIZE, rest % SLOT_SIZE))
}

impl Hosts {
    /// The factory of the remote workspace whose copy is `root`; while there is no connection, one is made in the
    /// background and the folder's views look again once it answers.
    pub(crate) fn there(&self, root: &Path, back: &Back) -> Option<There> {
        let map = ide_remote::registry::path_map(root)?;
        let bin = ide_remote::registry::bin_for(root)?;
        if !runs_orders(root) {
            return None;
        }
        let slot = self.slot(&bin);
        let mut hosts = self.hosts.borrow_mut();
        match hosts.get(&bin) {
            Some(Host::Connected(client)) if client.is_open() => {
                return Some(There {
                    client: Arc::clone(client),
                    map,
                    slot,
                });
            }
            Some(Host::Connecting) => return None,
            Some(Host::Missing(since)) if since.elapsed() < MISSING_FOR => return None,
            _ => {}
        }
        hosts.insert(bin.clone(), Host::Connecting);
        drop(hosts);
        connect(bin, slot, back.clone());
        None
    }

    /// The connection to the machine in `slot`, while it is open.
    pub(crate) fn client(&self, slot: u64) -> Option<Arc<Client>> {
        let bin = self.slots.borrow().get(usize::try_from(slot).ok()?)?.clone();
        match self.hosts.borrow().get(&bin) {
            Some(Host::Connected(client)) if client.is_open() => Some(Arc::clone(client)),
            _ => None,
        }
    }

    /// The factory of the machine in `slot`, with the paths of the first copy on it a window shows.
    pub(crate) fn there_in(&self, cx: &AppContext, slot: u64) -> Option<There> {
        let client = self.client(slot)?;
        let map = self.maps(cx, slot).into_iter().next()?;
        Some(There { client, map, slot })
    }

    /// The factories of the machines whose copies windows show, one each.
    pub(crate) fn connected(&self, cx: &AppContext) -> Vec<There> {
        let mut found: Vec<There> = Vec::new();
        for root in shown(cx) {
            if let Some(there) = self.there(&root, &cx.back())
                && !found.iter().any(|known| known.slot == there.slot)
            {
                found.push(there);
            }
        }
        found
    }

    /// The paths of the copies on the machine in `slot` that windows show.
    fn maps(&self, cx: &AppContext, slot: u64) -> Vec<PathMap> {
        let Some(bin) = usize::try_from(slot)
            .ok()
            .and_then(|at| self.slots.borrow().get(at).cloned())
        else {
            return Vec::new();
        };
        (shown(cx).iter())
            .filter(|root| ide_remote::registry::bin_for(root).as_deref() == Some(bin.as_path()))
            .filter_map(|root| ide_remote::registry::path_map(root))
            .collect()
    }

    fn slot(&self, bin: &Path) -> u64 {
        let mut slots = self.slots.borrow_mut();
        let at = slots.iter().position(|known| known == bin).unwrap_or_else(|| {
            slots.push(bin.to_path_buf());
            slots.len() - 1
        });
        u64::try_from(at).unwrap_or(u64::MAX)
    }

    fn reached(&self, bin: PathBuf, client: Option<Arc<Client>>) {
        let host = client.map_or_else(|| Host::Missing(Instant::now()), Host::Connected);
        self.hosts.borrow_mut().insert(bin, host);
    }
}

/// Connects to the server of the machine whose stand-ins are in `bin` off the main thread, then attaches the
/// machine's folders that windows show and has their views look again.
fn connect(bin: PathBuf, slot: u64, back: Back) {
    let store = back.with(|cx| cx.secrets().store());
    let work = move || {
        let client = crate::server_agents::connect_host(&bin, store.as_ref()).map(Arc::new);
        if let Some(client) = &client {
            listen(client, slot, back.clone());
        }
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                cx.leitstand_runtime().remote().hosts().reached(bin.clone(), client);
                attach_shown(cx, &bin);
            });
        });
    };
    if let Err(unstarted) = ide_core::thread::detach("reaching a remote factory", work) {
        ide_core::diag::report("reaching a remote factory", unstarted.error);
    }
}

/// Hands the factory's events from the server in `slot` to the main thread, with their paths as on this Mac.
fn listen(client: &Client, slot: u64, back: Back) {
    client.on_event(move |event| {
        let back = back.clone();
        match event {
            Some(ide_wire::Event::Factory(text)) => ide_core::main_thread::main_soon(move || {
                back.with(|cx| heard(cx, slot, &text));
            }),
            None => ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    for root in shown(cx) {
                        cx.leitstand().changed_elsewhere(&root);
                    }
                });
            }),
            Some(_) => {}
        }
    });
}

fn heard(cx: &AppContext, slot: u64, text: &str) {
    let Ok(mut event) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let hosts = cx.leitstand_runtime().remote().hosts();
    for map in hosts.maps(cx, slot) {
        moved(&mut event, &|path| map.to_here(path));
    }
    let Ok(event) = serde_json::from_value::<Event>(event) else {
        return;
    };
    match event {
        Event::SessionFed(id) => crate::server_agents::factory_fed(cx, session_of(slot, id)),
        event => super::took(cx, event),
    }
}

/// Attaches the copies on the machine whose stand-ins are in `bin` that windows show, with the user's defaults, and
/// has every remote folder's views look again.
fn attach_shown(cx: &AppContext, bin: &Path) {
    let mut defaults_sent = false;
    for root in shown(cx) {
        if ide_remote::registry::bin_for(&root).as_deref() == Some(bin)
            && let Some(there) = cx.leitstand_runtime().remote().hosts().there(&root, &cx.back())
        {
            if !defaults_sent {
                super::calls::tell_there(cx, there.clone(), super::settings_call());
                defaults_sent = true;
            }
            super::calls::tell_there(cx, there, Call::Attach(root.clone()));
        }
        cx.leitstand().changed_elsewhere(&root);
    }
}

/// The answer of the factory `there` to `call`, read as `T` with the paths as on this Mac, telling a factory that did
/// not answer in time from one that gave no answer.
pub(crate) fn reply_there<T: DeserializeOwned>(there: &There, call: &Call) -> Result<T, Unreached> {
    let text = outgoing(call, &there.map).ok_or(Unreached::Gone)?;
    match there.client.call(ide_wire::Call::Factory(text), super::ASK) {
        Ok(ide_wire::Reply::Answer(Some(answer))) => incoming(&answer, &there.map).ok_or(Unreached::Gone),
        reply => Err(super::unreached(reply)),
    }
}

/// The copies of remote workspaces the windows show.
pub(crate) fn shown(cx: &AppContext) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = (cx.windows().all().iter())
        .filter(|window| !window.is_closed())
        .filter_map(|window| window.folder().project_root())
        .filter(|root| is_remote(root))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// `call` with the paths of the copy as they are there.
pub(crate) fn outgoing(call: &impl Serialize, map: &PathMap) -> Option<String> {
    let mut value = serde_json::to_value(call).ok()?;
    moved(&mut value, &|path| map.to_there(path));
    serde_json::to_string(&value).ok()
}

/// The answer `text` with the paths there as they are in the copy.
pub(crate) fn incoming<T: DeserializeOwned>(text: &str, map: &PathMap) -> Option<T> {
    let mut value: Value = serde_json::from_str(text).ok()?;
    moved(&mut value, &|path| map.to_here(path));
    serde_json::from_value(value).ok()
}

/// Moves every text in `value` that is an absolute path `to` maps; others stay, as the orders' own words and the
/// paths outside the folder do.
fn moved(value: &mut Value, to: &dyn Fn(&Path) -> Option<PathBuf>) {
    match value {
        Value::String(text) if text.starts_with('/') => {
            if let Some(moved) = to(Path::new(text.as_str())).and_then(|path| path.to_str().map(str::to_owned)) {
                *text = moved;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| moved(item, to)),
        Value::Object(fields) => fields.values_mut().for_each(|field| moved(field, to)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_paths_cross_both_ways_and_others_stay() {
        let map = PathMap::new("/copies/app", "/opt/app");
        let call = Call::Detail(PathBuf::from("/copies/app"), ide_factory::OrderId("o1".into()));
        let text = outgoing(&call, &map).unwrap();
        assert!(text.contains("/opt/app") && !text.contains("/copies"), "{text}");
        let answer: Vec<String> =
            incoming(r#"["/opt/app/src/a.rs","/home/me/.local/x","fix /opt/app"]"#, &map).unwrap();
        assert_eq!(answer, ["/copies/app/src/a.rs", "/home/me/.local/x", "fix /opt/app"]);
    }

    #[test]
    fn every_machine_numbers_its_sessions_apart_from_the_own_server() {
        let own = SessionId::new(super::super::FACTORY_SESSIONS + 5);
        assert_eq!(there_of(own), None);
        assert_eq!(there_of(session_of(0, 5)), Some((0, 5)));
        assert_eq!(there_of(session_of(3, 7)), Some((3, 7)));
        assert_ne!(session_of(0, 7), session_of(1, 7));
        assert!(session_of(1000, SLOT_SIZE - 1).get() < ide_wire::SERVER_SESSIONS);
        assert_eq!(there_of(SessionId::new(ide_wire::SERVER_SESSIONS + 1)), None);
    }

    /// A client of a served hub, which `_dir` keeps the socket of.
    fn client(name: &str) -> (ide_core::testing::Scratch, Arc<Client>) {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = ide_server::Hub::new("9.9.9", |_| {});
        ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
        let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
        (dir, Arc::new(client))
    }

    #[test]
    fn each_machine_keeps_the_slot_it_got_first() {
        let hosts = Hosts::default();
        assert_eq!(hosts.slot(Path::new("/bins/a")), 0);
        assert_eq!(hosts.slot(Path::new("/bins/b")), 1);
        assert_eq!(hosts.slot(Path::new("/bins/a")), 0);
    }

    #[test]
    fn only_a_machine_whose_server_answered_has_a_connection() {
        let hosts = Hosts::default();
        let bin = PathBuf::from("/bins/a");
        let slot = hosts.slot(&bin);
        assert!(hosts.client(slot).is_none(), "not reached yet");
        let (_dir, client) = client("hosts-reached");
        hosts.reached(bin.clone(), Some(client));
        assert!(hosts.client(slot).is_some());
        hosts.reached(bin, None);
        assert!(hosts.client(slot).is_none(), "its server went missing");
        assert!(hosts.client(7).is_none(), "no machine has that slot");
    }

    #[test]
    fn without_windows_of_a_machines_copies_it_has_no_factory_to_reach() {
        let cx = AppContext::default();
        let hosts = Hosts::default();
        let (_dir, client) = client("hosts-unshown");
        let bin = PathBuf::from("/bins/a");
        let slot = hosts.slot(&bin);
        hosts.reached(bin, Some(client));
        assert!(hosts.maps(&cx, slot).is_empty());
        assert!(hosts.maps(&cx, 9).is_empty());
        assert!(hosts.there_in(&cx, slot).is_none());
        assert!(hosts.connected(&cx).is_empty());
        assert!(shown(&cx).is_empty());
        heard(&cx, slot, "not an event");
    }
}
