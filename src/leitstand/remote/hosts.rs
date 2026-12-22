//! The Software Factory of a remote workspace in the server on its machine (E305): the app reaches that server over a
//! connection of its own, made off the main thread on first need, and the folder's paths cross it as they are there.
//! Each machine gets a slot, which keeps the AI tabs' numbers of its orders' sessions apart from every other server's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::explain::Explained;
use ide_leitstand::wire::{Call, Event as FactoryEvent};
use ide_remote::path_map::PathMap;
use ide_server::Client;
use ide_session::SessionId;
use ide_ui_agent::Unreached;
use ide_wire::{Content, Event, FACTORY_SESSIONS, capability};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::sessions::is_factory;
use crate::context::AppContext;
use crate::leitstand::Back;
use crate::server_agents::Backoff;

/// Where the AI tabs' numbers of remote machines' order sessions begin, above the own server's.
const HOSTS_SESSIONS: u64 = FACTORY_SESSIONS + (1 << 46);
/// How many numbers each machine's order sessions get.
const SLOT_SIZE: u64 = 1 << 32;
/// How long a machine whose server did not answer is not asked again.
const MISSING_FOR: Duration = Duration::from_secs(60);

/// What is known of the server of one machine.
enum Host {
    Connecting,
    /// Connected since then.
    Connected(Arc<Client>, Instant),
    /// The connection ended, and the next one waits for its pause.
    Pausing,
    /// None answered as of then, with the words where one did but is of another version.
    Missing(Instant, Option<Explained>),
}

/// The servers of the machines of remote workspaces, by the stand-ins folder of their connection.
#[derive(Default)]
pub(crate) struct Hosts {
    hosts: RefCell<HashMap<PathBuf, Host>>,
    /// The pauses before each machine whose connection ended is reached again.
    pauses: RefCell<HashMap<PathBuf, Backoff>>,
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
    SessionId::new(HOSTS_SESSIONS + slot * SLOT_SIZE + id.saturating_sub(FACTORY_SESSIONS))
}

/// The slot and the number there of the tabs' session `session`, when a remote machine runs it.
pub(crate) fn there_of(session: SessionId) -> Option<(u64, u64)> {
    let rest = session.get().checked_sub(HOSTS_SESSIONS)?;
    (session.get() < ide_wire::SERVER_SESSIONS).then_some((rest / SLOT_SIZE, FACTORY_SESSIONS + rest % SLOT_SIZE))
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
            Some(Host::Connected(client, _)) if client.is_open() => {
                return Some(There {
                    client: Arc::clone(client),
                    map,
                    slot,
                });
            }
            // One that closed is about to be told as lost, which pauses first.
            Some(Host::Connecting | Host::Pausing | Host::Connected(..)) => return None,
            Some(Host::Missing(since, _)) if since.elapsed() < MISSING_FOR => return None,
            _ => {}
        }
        hosts.insert(bin.clone(), Host::Connecting);
        drop(hosts);
        connect(bin, slot, back.clone());
        None
    }

    /// What the last look for the server of the remote workspace whose copy is `root` found: its connection while it is
    /// open, or the words where it is of another version.
    pub(super) fn found(&self, root: &Path) -> Option<Result<Arc<Client>, Explained>> {
        let bin = ide_remote::registry::bin_for(root)?;
        match self.hosts.borrow().get(&bin)? {
            Host::Connected(client, _) if client.is_open() => Some(Ok(Arc::clone(client))),
            Host::Missing(_, Some(why)) => Some(Err(why.clone())),
            _ => None,
        }
    }

    /// The connection to the machine in `slot`, while it is open.
    pub(crate) fn client(&self, slot: u64) -> Option<Arc<Client>> {
        let bin = self.slots.borrow().get(usize::try_from(slot).ok()?)?.clone();
        match self.hosts.borrow().get(&bin) {
            Some(Host::Connected(client, _)) if client.is_open() => Some(Arc::clone(client)),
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

    /// Lets go of `client`, whose connection ended or whose server stopped answering; its machine and how long it was
    /// up, where it is the one in use.
    fn let_go(&self, client: &Arc<Client>) -> Option<(PathBuf, Duration)> {
        let mut hosts = self.hosts.borrow_mut();
        let (bin, since) = hosts.iter().find_map(|(bin, host)| match host {
            Host::Connected(kept, since) if Arc::ptr_eq(kept, client) => Some((bin.clone(), *since)),
            _ => None,
        })?;
        hosts.insert(bin.clone(), Host::Pausing);
        Some((bin, since.elapsed()))
    }

    /// The pause before the machine of `bin` is reached again, whose connection was `up` for so long and ended while a
    /// session on it was still `joining` or not.
    fn pause(&self, bin: &Path, up: Duration, joining: bool) -> Duration {
        let mut pauses = self.pauses.borrow_mut();
        let mut backoff = pauses.remove(bin).unwrap_or_default().after(up, joining);
        let pause = backoff.next();
        pauses.insert(bin.to_path_buf(), backoff);
        pause
    }

    /// The pause of the machine of `bin` is over, so the next need for its factory connects.
    fn paused(&self, bin: &Path) {
        (self.hosts.borrow_mut()).retain(|known, host| known != bin || !matches!(host, Host::Pausing));
    }

    fn reached(&self, bin: PathBuf, client: Result<Arc<Client>, Option<Explained>>) {
        let now = Instant::now();
        let host = client.map_or_else(|why| Host::Missing(now, why), |client| Host::Connected(client, now));
        self.hosts.borrow_mut().insert(bin, host);
    }
}

/// The connection `client` ended or its server stopped answering: the folders on its machine show that, and look
/// again after a pause, which grows while the connections keep ending soon (E425).
fn lost(cx: &AppContext, client: &Arc<Client>) {
    let hosts = cx.leitstand_runtime().remote().hosts();
    let Some((bin, up)) = hosts.let_go(client) else {
        return;
    };
    let slot = hosts.slot(&bin);
    let pause = hosts.pause(&bin, up, crate::server_agents::joining(cx, in_slot(slot)));
    crate::server_agents::factory_disconnected(cx, in_slot(slot), None);
    look_again(cx, &bin);
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            cx.leitstand_runtime().remote().hosts().paused(&bin);
            look_again(cx, &bin);
            connect_followed(cx, &bin, slot);
        });
    });
}

/// Whether a session is one of the machine's in `slot`.
fn in_slot(slot: u64) -> impl Fn(SessionId) -> bool + Copy {
    move |session| there_of(session).is_some_and(|(of, _)| of == slot)
}

/// Connects to the machine in `slot` again where tabs follow its sessions, as no view may ask for its factory.
fn connect_followed(cx: &AppContext, bin: &Path, slot: u64) {
    if !crate::server_agents::follows(cx, in_slot(slot)) {
        return;
    }
    let root = (shown(cx).into_iter()).find(|root| ide_remote::registry::bin_for(root).as_deref() == Some(bin));
    if let Some(root) = root {
        let _ = cx.leitstand_runtime().remote().hosts().there(&root, &cx.back());
    }
}

/// No server answered at the machine in `slot`, for `why` where it is of another version: the tabs on its sessions show
/// that, and it is looked for again while there are any.
fn missing(cx: &AppContext, bin: PathBuf, slot: u64, why: Option<Explained>) {
    if !crate::server_agents::follows(cx, in_slot(slot)) {
        return;
    }
    crate::server_agents::factory_disconnected(cx, in_slot(slot), Some(why));
    let back = cx.back();
    ide_core::main_thread::main_after(MISSING_FOR, move || {
        back.with(|cx| connect_followed(cx, &bin, slot));
    });
}

/// Has the views of the folders on the machine whose stand-ins are in `bin` look again.
fn look_again(cx: &AppContext, bin: &Path) {
    for root in shown(cx) {
        if ide_remote::registry::bin_for(&root).as_deref() == Some(bin) {
            cx.leitstand().changed_elsewhere(&root);
        }
    }
}

/// Connects to the server of the machine whose stand-ins are in `bin` off the main thread, then attaches the
/// machine's folders that windows show and has their views look again.
fn connect(bin: PathBuf, slot: u64, back: Back) {
    let store = back.with(|cx| cx.secrets().connections());
    let work = move || {
        let client = crate::server_agents::connect_host(&bin, store.as_ref()).map(Arc::new);
        if let Ok(client) = &client {
            listen(client, slot, back.clone());
        }
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                (cx.leitstand_runtime().remote().hosts()).reached(bin.clone(), client.clone());
                match client {
                    Ok(client) => {
                        crate::server_agents::follow_health(cx, &client, |cx, client| lost(cx, &client));
                        if !client.is_open() {
                            return lost(cx, &client);
                        }
                        crate::server_agents::factory_connected(cx, in_slot(slot));
                    }
                    Err(why) => missing(cx, bin.clone(), slot, why),
                }
                attach_shown(cx, &bin);
            });
        });
    };
    if let Err(unstarted) = ide_core::thread::detach("reaching a remote factory", work) {
        ide_core::diag::report("reaching a remote factory", unstarted.error);
    }
}

/// Hands the factory's events from the server in `slot` to the main thread, with their paths as on this Mac.
fn listen(client: &Arc<Client>, slot: u64, back: Back) {
    let link = Arc::downgrade(client);
    client.on_event(move |event| {
        let (back, link) = (back.clone(), link.clone());
        match event {
            Some(Event::Addon { addon, event }) if addon == capability::ORDERS => {
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| heard(cx, slot, &event));
                });
            }
            Some(Event::SessionFed { id }) if is_factory(SessionId::new(id)) => {
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| crate::server_agents::factory_fed(cx, session_of(slot, id)));
                });
            }
            None => ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    if let Some(client) = link.upgrade() {
                        lost(cx, &client);
                    }
                });
            }),
            Some(_) => {}
        }
    });
}

fn heard(cx: &AppContext, slot: u64, event: &Content) {
    let Ok(mut event) = event.read::<Value>() else {
        return;
    };
    let hosts = cx.leitstand_runtime().remote().hosts();
    for map in hosts.maps(cx, slot) {
        moved(&mut event, &|path| map.to_here(path));
    }
    if let Ok(event) = serde_json::from_value::<FactoryEvent>(event) {
        super::took(cx, event);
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
    let call = outgoing(call, &there.map).ok_or(Unreached::Gone)?;
    let answer = super::asked_factory(&there.client, &call, super::ASK)?;
    incoming(&answer, &there.map).ok_or(Unreached::Gone)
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
pub(crate) fn outgoing(call: &impl Serialize, map: &PathMap) -> Option<Value> {
    let mut value = serde_json::to_value(call).ok()?;
    moved(&mut value, &|path| map.to_there(path));
    Some(value)
}

/// The `answer` with the paths there as they are in the copy.
pub(crate) fn incoming<T: DeserializeOwned>(answer: &Content, map: &PathMap) -> Option<T> {
    let mut value: Value = answer.read().ok()?;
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
        let call = Call::Detail {
            root: PathBuf::from("/copies/app"),
            order: ide_factory::OrderId("o1".into()),
        };
        let text = outgoing(&call, &map).unwrap().to_string();
        assert!(text.contains("/opt/app") && !text.contains("/copies"), "{text}");
        let answer = Content::of(&["/opt/app/src/a.rs", "/home/me/.local/x", "fix /opt/app"]).unwrap();
        let answer: Vec<String> = incoming(&answer, &map).unwrap();
        assert_eq!(answer, ["/copies/app/src/a.rs", "/home/me/.local/x", "fix /opt/app"]);
    }

    #[test]
    fn every_machine_numbers_its_sessions_apart_from_the_own_server() {
        let own = SessionId::new(FACTORY_SESSIONS + 5);
        assert_eq!(there_of(own), None);
        let number = |id| FACTORY_SESSIONS + id;
        assert_eq!(there_of(session_of(0, number(5))), Some((0, number(5))));
        assert_eq!(there_of(session_of(3, number(7))), Some((3, number(7))));
        assert_ne!(session_of(0, number(7)), session_of(1, number(7)));
        assert!(session_of(1000, number(SLOT_SIZE - 1)).get() < ide_wire::SERVER_SESSIONS);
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
        hosts.reached(bin.clone(), Ok(Arc::clone(&client)));
        assert!(hosts.client(slot).is_some());
        assert!(hosts.let_go(&client).is_some_and(|(lost, _)| lost == bin));
        assert!(hosts.client(slot).is_none(), "it stopped answering");
        assert!(hosts.let_go(&client).is_none(), "its end is told once");
        hosts.reached(bin.clone(), Ok(client));
        assert!(hosts.client(slot).is_some());
        hosts.reached(bin, Err(None));
        assert!(hosts.client(slot).is_none(), "its server went missing");
        assert!(hosts.client(7).is_none(), "no machine has that slot");
    }

    #[test]
    fn a_machine_whose_connections_keep_ending_is_reached_again_further_and_further_apart() {
        let hosts = Hosts::default();
        let (_dir, client) = client("hosts-pauses");
        let (bin, other) = (PathBuf::from("/bins/a"), PathBuf::from("/bins/b"));
        let mut pauses = Vec::new();
        for _ in 0..3 {
            hosts.reached(bin.clone(), Ok(Arc::clone(&client)));
            let (lost, up) = hosts.let_go(&client).expect("the one in use");
            assert!(matches!(hosts.hosts.borrow().get(&bin), Some(Host::Pausing)));
            pauses.push(hosts.pause(&lost, up, false).as_secs());
            hosts.paused(&bin);
            assert!(
                hosts.hosts.borrow().get(&bin).is_none(),
                "the next need for it connects"
            );
        }
        assert_eq!(pauses, [1, 2, 4], "a new connection alone does not start them anew");
        assert_eq!(hosts.pause(&other, Duration::ZERO, false).as_secs(), 1, "each its own");
        let up = Duration::from_secs(300);
        assert_eq!(
            hosts.pause(&bin, up, true).as_secs(),
            8,
            "a thread may still be on its way"
        );
        assert_eq!(hosts.pause(&bin, up, false).as_secs(), 1);
        hosts.reached(bin.clone(), Ok(client));
        hosts.paused(&bin);
        assert!(
            !hosts.hosts.borrow().is_empty(),
            "a pause that ends late leaves a connection"
        );
    }

    #[test]
    fn without_windows_of_a_machines_copies_it_has_no_factory_to_reach() {
        let cx = AppContext::default();
        let hosts = Hosts::default();
        let (_dir, client) = client("hosts-unshown");
        let bin = PathBuf::from("/bins/a");
        let slot = hosts.slot(&bin);
        hosts.reached(bin, Ok(client));
        assert!(hosts.maps(&cx, slot).is_empty());
        assert!(hosts.maps(&cx, 9).is_empty());
        assert!(hosts.there_in(&cx, slot).is_none());
        assert!(hosts.connected(&cx).is_empty());
        assert!(shown(&cx).is_empty());
        heard(&cx, slot, &Content::of("not an event").unwrap());
    }
}
