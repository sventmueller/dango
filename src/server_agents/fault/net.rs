//! The connection between the Mac and its server as the harness breaks it: a real [`Client`] behind the app's [`Way`],
//! which loses the replies of calls the server carried out, holds calls back to deliver them late, and closes the
//! connection right after a call went out.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ide_server::{Client, SessionOutcome};
use ide_session::{Command, HandleCall, HandleReply, Reply};
use ide_ui_agent::Unreached;
use ide_wire::{ClientKind, Endpoint, Event};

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
    keeps: bool,
    lose: usize,
    lose_reads: usize,
    delay: usize,
    cut: bool,
    held: Vec<Held>,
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
    /// The newest protocol the Mac offers, as an older Mac would.
    speaks: Mutex<Option<u32>>,
}

impl Net {
    pub(super) fn new() -> (Arc<Net>, Receiver<News>) {
        let (news, heard) = mpsc::channel();
        let net = Net {
            wire: Mutex::default(),
            news,
            speaks: Mutex::default(),
        };
        (Arc::new(net), heard)
    }

    fn wire(&self) -> MutexGuard<'_, Wire> {
        self.wire.lock().expect("the network's state")
    }

    /// Has the Mac offer protocols only up to `newest` from the next connection on.
    pub(super) fn speak_up_to(&self, newest: u32) {
        *self.speaks.lock().expect("the protocol") = Some(newest);
    }

    /// The connection there is.
    pub(super) fn client(&self) -> Option<Arc<Client>> {
        self.wire().client.clone()
    }

    /// Connects anew to the server at `endpoint`, as the app does once it finds it again.
    pub(super) fn connect(&self, endpoint: &Endpoint) {
        let newest = *self.speaks.lock().expect("the protocol");
        let client = match newest {
            Some(newest) => Client::connect_speaking(endpoint, ClientKind::Mac, "1", newest),
            None => Client::connect(endpoint, ClientKind::Mac, "1"),
        };
        let client = client.expect("the Mac connects");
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
        wire.keeps = client.keeps_ids();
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

fn is_read(command: &Command) -> bool {
    matches!(
        command,
        Command::TakeMarked(_) | Command::TakeDelta(_) | Command::TakeWhole(_)
    )
}

impl Way for Net {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        if !is_read(command) {
            let client = self.wire().client.clone().ok_or(Unreached::Unreachable)?;
            return client.plain(id, command, wait);
        }
        let (client, fault) = self.fault(true);
        let reply = client.ok_or(Unreached::Unreachable)?.plain(id, command, wait);
        match fault {
            Fault::None => reply,
            _ => Err(Unreached::Unanswered),
        }
    }

    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>> {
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

    fn keeps_ids(&self) -> bool {
        self.wire().keeps
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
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

    fn running(&self, resume: &str, wait: Duration) -> Option<u64> {
        self.wire().client.clone()?.running(resume, wait)
    }

    fn end(&self, id: u64, wait: Duration) {
        if let Some(client) = self.wire().client.clone() {
            client.end(id, wait);
        }
    }
}
