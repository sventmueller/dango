//! The connection between the Mac and its server as the harness breaks it: a real [`Client`] behind the app's [`Way`],
//! which loses the replies of calls the server carried out, holds calls back to deliver them late, and closes the
//! connection right after a call went out.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ide_agent_host::reach::Unreached;
use ide_server_client::{Client, Expected, Front, SessionOutcome, Turn};
use ide_session::{Command, HandleCall, HandleReply, Reply};
use ide_wire::{ClientKind, Endpoint, Event, SessionEntry};

use super::super::way::Way;

/// What happens to the next call.
enum Fault {
    None,
    /// The server carries it out and its reply is lost.
    Lose,
    /// It is held back and reaches the server only when [`Net::deliver_late`] says so.
    Delay,
    /// The server carries it out and the connection closes before the reply comes.
    Cut,
}

/// A call held back on its way.
struct Held {
    id: u64,
    once: String,
    command: Command,
}

#[derive(Default)]
struct Wire {
    client: Option<Arc<Client>>,
    lose: usize,
    lose_reads: usize,
    /// How many reads the server refuses for now, without running them (E473).
    refuse_reads: usize,
    /// How many calls under an id it refuses so.
    refuse: usize,
    /// Whether the answers to reads of feeds cannot be read here.
    garbled: bool,
    delay: usize,
    cut: bool,
    held: Vec<Held>,
    /// How many replies to a rejoin's commands get lost.
    lose_joins: usize,
    /// The sessions the server counts as released while idle, until a call wakes them.
    asleep: HashSet<u64>,
    /// How often a call of the Mac's woke one.
    woken: usize,
    /// The commands that went out without an id, in their order.
    heard: Vec<Command>,
    /// Whether a batch came with additions to texts the Mac held (E462).
    added: bool,
    /// The sessions whose whole thread was asked for, in their order, with how many were under way with each.
    wholes: Vec<(u64, usize)>,
    under_way: usize,
}

/// What the connection heard that the Mac acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum News {
    /// A session published something for its feeds.
    Fed(u64),
    /// A workspace's tabs changed.
    Tabs,
}

/// The faulty network; it hands what its connection hears to the harness.
pub(super) struct Net {
    wire: Mutex<Wire>,
    news: Sender<News>,
}

impl Net {
    pub(super) fn new() -> (Arc<Net>, Receiver<News>) {
        let (news, heard) = mpsc::channel();
        let net = Net {
            wire: Mutex::default(),
            news,
        };
        (Arc::new(net), heard)
    }

    fn wire(&self) -> MutexGuard<'_, Wire> {
        self.wire.lock().expect("the network's state")
    }

    /// The connection there is.
    pub(super) fn client(&self) -> Option<Arc<Client>> {
        self.wire().client.clone()
    }

    /// Connects anew to the server at `endpoint`, as the app does once it finds it again.
    pub(super) fn connect(&self, endpoint: &Endpoint) {
        let client = Client::connect(endpoint, ClientKind::Mac, "1").expect("the Mac connects");
        let news = self.news.clone();
        client.on_event(move |event| {
            let heard = match event {
                Some(Event::SessionFed { id }) => News::Fed(id),
                Some(Event::TabsChanged { .. }) => News::Tabs,
                _ => return,
            };
            let _ = news.send(heard);
        });
        let mut wire = self.wire();
        wire.client = Some(Arc::new(client));
    }

    /// The connection closes.
    pub(super) fn cut(&self) {
        self.wire().client = None;
    }

    pub(super) fn is_up(&self) -> bool {
        self.wire().client.as_ref().is_some_and(|client| client.is_open())
    }

    /// The replies of the next `calls` that change something get lost after the server carried them out.
    pub(super) fn lose(&self, calls: usize) {
        self.wire().lose = calls;
    }

    /// The replies of the next `reads` of a feed get lost after the server handed out their batch.
    pub(super) fn lose_reads(&self, reads: usize) {
        self.wire().lose_reads = reads;
    }

    /// The server refuses the next `reads` of a feed, as its queue is full.
    pub(super) fn refuse_reads(&self, reads: usize) {
        self.wire().refuse_reads = reads;
    }

    /// The server refuses the next `calls` under an id, as its queue is full.
    pub(super) fn refuse(&self, calls: usize) {
        self.wire().refuse = calls;
    }

    /// The answers to reads of feeds cannot be read here from now on, or can again.
    pub(super) fn garble(&self, garbled: bool) {
        self.wire().garbled = garbled;
    }

    /// The replies of the next `calls` without an id that are no read of a feed, as a rejoin makes, get lost.
    pub(super) fn lose_joins(&self, calls: usize) {
        self.wire().lose_joins = calls;
    }

    /// The server released session `id` while it was idle, which takes it longer than a test may wait.
    pub(super) fn sleep(&self, id: u64) {
        self.wire().asleep.insert(id);
    }

    /// Something turns to session `id`, which wakes it; whether it slept.
    pub(super) fn wake(&self, id: u64) -> bool {
        self.wire().asleep.remove(&id)
    }

    /// How often a call of the Mac's woke a session.
    pub(super) fn woken(&self) -> usize {
        self.wire().woken
    }

    /// The commands that went out without an id since this was asked last.
    pub(super) fn heard(&self) -> Vec<Command> {
        std::mem::take(&mut self.wire().heard)
    }

    /// Whether a batch came with additions to texts the Mac held.
    pub(super) fn added(&self) -> bool {
        self.wire().added
    }

    /// The sessions whose whole thread was asked for since this was asked last, with how many were under way with each.
    pub(super) fn wholes(&self) -> Vec<(u64, usize)> {
        std::mem::take(&mut self.wire().wholes)
    }

    /// The Mac called session `id`, which wakes it.
    fn called(&self, id: u64) {
        if self.wake(id) {
            self.wire().woken += 1;
        }
    }

    /// The next `calls` under an id are held back on their way.
    pub(super) fn delay(&self, calls: usize) {
        self.wire().delay = calls;
    }

    /// The connection closes right after the next call under an id went out.
    pub(super) fn cut_after_next(&self) {
        self.wire().cut = true;
    }

    /// The calls held back reach the server now, over the connection there is; how many did.
    pub(super) fn deliver_late(&self) -> usize {
        let (client, held) = {
            let mut wire = self.wire();
            (wire.client.clone(), std::mem::take(&mut wire.held))
        };
        let client = client.expect("a connection to deliver over");
        for held in &held {
            let _ = client.command_once(held.id, &held.once, &held.command, WAIT);
        }
        held.len()
    }

    fn fault(&self, read: bool) -> (Option<Arc<Client>>, Fault) {
        let mut wire = self.wire();
        let fault = if read {
            take(&mut wire.lose_reads).map_or(Fault::None, |()| Fault::Lose)
        } else if std::mem::take(&mut wire.cut) {
            Fault::Cut
        } else if take(&mut wire.delay).is_some() {
            Fault::Delay
        } else if take(&mut wire.lose).is_some() {
            Fault::Lose
        } else {
            Fault::None
        };
        (wire.client.clone(), fault)
    }
}

/// How long a late call may take.
const WAIT: Duration = Duration::from_secs(10);

/// Counts `left` down; `None` once it is spent.
fn take(left: &mut usize) -> Option<()> {
    let some = (*left > 0).then_some(());
    *left = left.saturating_sub(1);
    some
}

pub(super) fn is_read(command: &Command) -> bool {
    matches!(command, Command::Read(_) | Command::Open(_))
}

impl Way for Net {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        if !matches!(command, Command::Thread | Command::Offer | Command::Settings) {
            self.called(id);
        }
        self.wire().heard.push(command.clone());
        if !is_read(command) {
            let (client, lost) = {
                let mut wire = self.wire();
                (wire.client.clone(), take(&mut wire.lose_joins).is_some())
            };
            let reply = client.ok_or(Unreached::Unreachable)?.plain(id, command, wait);
            return if lost { Err(Unreached::Unanswered) } else { reply };
        }
        if take(&mut self.wire().refuse_reads).is_some() {
            return Err(Unreached::Unreachable);
        }
        let (client, fault) = self.fault(true);
        let whole = matches!(command, Command::Open(_));
        if whole {
            let mut wire = self.wire();
            wire.under_way += 1;
            let under_way = wire.under_way;
            wire.wholes.push((id, under_way));
        }
        let reply = client.map(|client| client.plain(id, command, wait));
        self.wire().under_way -= usize::from(whole);
        let reply = reply.ok_or(Unreached::Unreachable)?;
        if serde_json::to_string(&reply.as_ref().ok()).is_ok_and(|reply| reply.contains("\"grown\":[")) {
            self.wire().added = true;
        }
        if self.wire().garbled {
            return Err(Unreached::Mismatch);
        }
        match fault {
            Fault::None => reply,
            _ => Err(Unreached::Unanswered),
        }
    }

    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>> {
        self.called(id);
        if take(&mut self.wire().refuse).is_some() {
            return Some(SessionOutcome::Busy("the queue is full".into()));
        }
        let (client, fault) = self.fault(false);
        let Some(client) = client else {
            return Some(SessionOutcome::NotSent);
        };
        let outcome = match fault {
            Fault::Delay => {
                let held = Held {
                    id,
                    once: once.to_owned(),
                    command: command.clone(),
                };
                self.wire().held.push(held);
                return Some(SessionOutcome::Unanswered);
            }
            _ => client.once(id, once, command, wait)?,
        };
        match fault {
            Fault::Lose => Some(SessionOutcome::Unanswered),
            Fault::Cut => {
                self.cut();
                Some(SessionOutcome::Unanswered)
            }
            _ => Some(outcome),
        }
    }

    fn runs_once(&self) -> bool {
        true
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
        if !matches!(call, HandleCall::SessionId) {
            self.called(id);
        }
        self.wire().client.clone()?.handle(id, call, wait)
    }

    fn handle_once(
        &self,
        id: u64,
        once: &str,
        call: &HandleCall,
        wait: Duration,
    ) -> Option<SessionOutcome<HandleReply>> {
        let (client, fault) = self.fault(false);
        let Some(client) = client else {
            return Some(SessionOutcome::NotSent);
        };
        if matches!(fault, Fault::Delay) {
            return Some(SessionOutcome::Unanswered);
        }
        let outcome = Way::handle_once(&*client, id, once, call, wait)?;
        match fault {
            Fault::None => Some(outcome),
            _ => Some(SessionOutcome::Unanswered),
        }
    }

    fn sessions(&self, wait: Duration) -> Option<Vec<SessionEntry>> {
        let client = self.wire().client.clone()?;
        let mut entries = client.sessions(wait)?;
        let wire = self.wire();
        for entry in &mut entries {
            entry.parked |= wire.asleep.contains(&entry.id);
        }
        Some(entries)
    }

    fn end(&self, id: u64, wait: Duration) {
        if let Some(client) = self.wire().client.clone() {
            client.end(id, wait);
        }
    }

    fn turn(&self, front: &Front) -> Option<Turn> {
        self.client()?.turn(front)
    }

    fn expect_turn(&self, front: &Front) -> Option<Expected> {
        self.client()?.expect_turn(front)
    }

    fn is_open(&self) -> bool {
        self.is_up()
    }
}
