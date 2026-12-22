//! The terminals the server holds (docs/phase-22.md, E290): each runs in a PTY of the server with its own emulator,
//! and every client view attached to it gets the raw output, beginning with what came before it attached.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use ide_core::{Ending, LockIgnoringPoison, Spawner};
use ide_server_common::seats::Seat;
use ide_terminal::{Event as TerminalEvent, Foreground, Options, Program, Session, Size, Tap};
use ide_wire::{
    Event, Message, OpenedTerminal, PROTOCOL, Reply, TerminalFront, TerminalInfo, TerminalList, TerminalProgram,
    TerminalSpec, refusal,
};

use crate::hub::Hub;
use crate::roster::Roster;

mod views;

use views::{Account, View};

/// The output kept for a view that attaches later, about a screenful of history for a busy program.
const BACKLOG: usize = 2 * 1024 * 1024;
/// How long capturing the login shell's environment may take before the server's own environment is used.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the server looks what runs in front of its terminals.
const FRONT_CHECK: Duration = Duration::from_millis(250);

pub(crate) struct Terminals {
    hub: Weak<Hub>,
    next: AtomicU64,
    next_view: AtomicU64,
    held: Mutex<HashMap<u64, Arc<Held>>>,
    environment: OnceLock<Vec<(String, String)>>,
    watching: OnceLock<()>,
    account: Arc<Account>,
    /// The list as the clients know it.
    listed: Roster<TerminalInfo>,
    /// Whether a title changed since the last look at the list.
    retitled: AtomicBool,
}

struct Held {
    session: OnceLock<Session>,
    cwd: PathBuf,
    name: Option<String>,
    title: Mutex<String>,
    relay: Mutex<Relay>,
    front: Mutex<Option<(TerminalFront, bool)>>,
}

struct Relay {
    backlog: VecDeque<u8>,
    views: Vec<(u64, Arc<View>)>,
    ended: bool,
    account: Arc<Account>,
}

impl Relay {
    fn new(account: &Arc<Account>) -> Relay {
        Relay {
            backlog: VecDeque::new(),
            views: Vec::new(),
            ended: false,
            account: Arc::clone(account),
        }
    }

    /// Adds view `id`, unless the terminal ended, whose views are gone, so `view` sends what waits and ends.
    fn join(&mut self, id: u64, view: Arc<View>) {
        if self.ended {
            view.finish();
        } else {
            self.views.push((id, view));
        }
    }

    /// The terminal ended: its views send what waits for them and go, and one attaching late does not stay.
    fn end(&mut self) {
        self.ended = true;
        for (_, view) in self.views.drain(..) {
            view.finish();
        }
    }

    /// Takes view `id` out, whose client went away.
    fn leave(&mut self, id: u64) -> Option<Arc<View>> {
        let at = self.views.iter().position(|(view, _)| *view == id)?;
        Some(self.views.remove(at).1)
    }

    fn hear(&mut self, bytes: &[u8]) {
        self.backlog.extend(bytes);
        if self.backlog.len() > BACKLOG {
            let mut cut = self.backlog.len() - BACKLOG;
            while self.backlog.get(cut).is_some_and(|byte| *byte != b'\n') {
                cut += 1;
            }
            self.backlog.drain(..cut.min(self.backlog.len()));
        }
        let chunk: Arc<[u8]> = Arc::from(bytes);
        self.views.retain(|(_, view)| view.offer(&chunk));
        self.account.relieve();
    }
}

impl Terminals {
    pub(crate) fn new(hub: Weak<Hub>) -> Terminals {
        Terminals {
            hub,
            next: AtomicU64::new(first_id()),
            next_view: AtomicU64::new(1),
            held: Mutex::new(HashMap::new()),
            environment: OnceLock::new(),
            watching: OnceLock::new(),
            account: Arc::new(Account::default()),
            listed: Roster::default(),
            retitled: AtomicBool::new(false),
        }
    }

    /// The running terminals by id.
    fn registry(&self) -> MutexGuard<'_, HashMap<u64, Arc<Held>>> {
        self.held.lock_ignoring_poison()
    }

    /// Starts the terminal `spec` describes.
    pub(crate) fn open(&self, spec: TerminalSpec) -> io::Result<OpenedTerminal> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let held = Arc::new(Held {
            session: OnceLock::new(),
            cwd: spec.cwd.clone(),
            name: spec.name.clone(),
            title: Mutex::new(String::new()),
            relay: Mutex::new(Relay::new(&self.account)),
            front: Mutex::new(None),
        });
        let environment = if spec.env.is_empty() {
            self.environment().to_vec()
        } else {
            spec.env.clone()
        };
        let options = options(spec, Arc::downgrade(&held));
        let spawner: Arc<dyn Spawner> = Arc::new(ide_process::Supervisor::global().clone());
        let listener = self.listener(id, Arc::downgrade(&held));
        // A program may end before its start returns, and its end is told once.
        self.registry().insert(id, Arc::clone(&held));
        let session = Session::spawn(&spawner, &environment, options, listener).inspect_err(|_| {
            self.registry().remove(&id);
        })?;
        let pid = session.pid();
        let _ = held.session.set(session);
        self.watch_fronts();
        if let Some(hub) = self.hub.upgrade() {
            self.tell_changes(&hub);
        }
        Ok(OpenedTerminal { id, pid })
    }

    /// Tells the clients where the list shows something else than they know.
    fn tell_changes(&self, hub: &Hub) {
        if let Some(revision) = self.listed.look(|| self.list()) {
            hub.broadcast(&Event::TerminalsChanged { revision });
        }
    }

    /// The list for a client that asks for it.
    pub(crate) fn asked(&self, hub: &Hub) -> TerminalList {
        let (revision, terminals, news) = self.listed.ask(|| self.list());
        if let Some(revision) = news {
            hub.broadcast(&Event::TerminalsChanged { revision });
        }
        TerminalList { revision, terminals }
    }

    /// Starts, once, the thread that tells the clients when what runs in front of a terminal changes.
    fn watch_fronts(&self) {
        if self.watching.set(()).is_err() {
            return;
        }
        let hub = self.hub.clone();
        let spawned = std::thread::Builder::new()
            .name("terminal-fronts".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(FRONT_CHECK);
                    let Some(hub) = hub.upgrade() else { return };
                    let terminals = hub.terminals();
                    let changes = terminals.front_changes();
                    if terminals.retitled.swap(false, Ordering::Relaxed) || !changes.is_empty() {
                        terminals.tell_changes(&hub);
                    }
                    for event in changes {
                        hub.broadcast(&event);
                    }
                }
            });
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("cannot start the terminal watch: {error}"));
        }
    }

    fn front_changes(&self) -> Vec<Event> {
        let held: Vec<(u64, Arc<Held>)> = self
            .held
            .lock_ignoring_poison()
            .iter()
            .map(|(id, held)| (*id, Arc::clone(held)))
            .collect();
        let mut changes = Vec::new();
        for (id, held) in held {
            let Some(session) = held.session.get() else { continue };
            let now = (front(session.foreground()), session.reads_password());
            let mut known = held.front.lock_ignoring_poison();
            if known.as_ref() != Some(&now) {
                changes.push(Event::TerminalFront {
                    id,
                    front: now.0.clone(),
                    password: now.1,
                    pid: session.pid(),
                });
                *known = Some(now);
            }
        }
        changes
    }

    /// What runs in front of every terminal, as last seen, for a client that just finished its handshake.
    pub(crate) fn fronts(&self) -> Vec<Event> {
        let held = self.registry();
        held.iter()
            .filter_map(|(id, held)| {
                let (front, password) = held.front.lock_ignoring_poison().clone()?;
                Some(Event::TerminalFront {
                    id: *id,
                    front,
                    password,
                    pid: held.session.get().map_or(0, |session| session.pid()),
                })
            })
            .collect()
    }

    fn listener(&self, id: u64, held: Weak<Held>) -> impl Fn(TerminalEvent) + Send + Sync + 'static {
        let hub = self.hub.clone();
        move |event| match event {
            TerminalEvent::Title(title) => {
                if let Some(held) = held.upgrade() {
                    *held.title.lock_ignoring_poison() = title.unwrap_or_default();
                }
                if let Some(hub) = hub.upgrade() {
                    hub.terminals().retitled.store(true, Ordering::Relaxed);
                }
            }
            TerminalEvent::Exited(ending) => {
                if let Some(hub) = hub.upgrade() {
                    hub.terminals().ended(&hub, id, ending);
                }
            }
            _ => {}
        }
    }

    fn ended(&self, hub: &Hub, id: u64, ending: Ending) {
        let Some(held) = self.registry().remove(&id) else {
            return;
        };
        held.relay.lock_ignoring_poison().end();
        let code = match ending {
            Ending::Code(code) => Some(code),
            Ending::Signal(_) | Ending::Unknown => None,
        };
        hub.tabs().terminal_ended(id);
        hub.broadcast(&Event::TerminalEnded { id, code });
        self.tell_changes(hub);
    }

    /// The login shell's environment, captured once; the server's own where that fails.
    fn environment(&self) -> &[(String, String)] {
        self.environment.get_or_init(|| {
            let home = ide_core::paths::home();
            let shell = ide_core::shell_env::user_shell();
            ide_process::shell_env::capture(ide_process::Supervisor::global(), &shell, &home, CAPTURE_TIMEOUT)
                .unwrap_or_else(|_| std::env::vars().collect())
        })
    }

    pub(crate) fn list(&self) -> Vec<TerminalInfo> {
        let held = self.registry();
        let mut infos: Vec<TerminalInfo> = held
            .iter()
            .filter_map(|(id, held)| {
                let session = held.session.get()?;
                Some(TerminalInfo {
                    id: *id,
                    cwd: held.cwd.clone(),
                    title: held.title.lock_ignoring_poison().clone(),
                    front: front(session.foreground()),
                    password: session.reads_password(),
                    running: session.is_running(),
                    name: held.name.clone(),
                    pid: session.pid(),
                })
            })
            .collect();
        infos.sort_by_key(|info| info.id);
        infos
    }

    /// The coding agents that run in front of the terminals, by name.
    pub(crate) fn agents_in_front(&self) -> Vec<String> {
        let held = self.registry();
        (held.values())
            .filter_map(|held| match held.session.get()?.foreground() {
                Foreground::Agent(agent) => Some(format!("{agent:?}")),
                _ => None,
            })
            .collect()
    }

    /// The last `rows` rows of terminal `id` up to its cursor, at most `bytes`, with its title and the program that
    /// runs in front, `None` while the shell waits; `None` when it is gone. The iPhone reads terminals so (E304).
    pub(crate) fn tail(&self, id: u64, rows: usize, bytes: usize) -> Option<(String, Vec<String>, Option<String>)> {
        let held = self.session(id)?;
        let session = held.session.get()?;
        let title = held.title.lock_ignoring_poison().clone();
        let running = match session.foreground() {
            Foreground::Shell(_) | Foreground::Unknown => None,
            other => foreground_name(other),
        };
        Some((title, session.tail_rows(rows, bytes), running))
    }

    /// Types `bytes` into terminal `id` as a view would; whether it exists.
    pub(crate) fn type_bytes(&self, id: u64, bytes: &[u8]) -> bool {
        let Some(held) = self.session(id) else { return false };
        let Some(session) = held.session.get() else {
            return false;
        };
        session.write(bytes.to_vec());
        true
    }

    /// Whether terminal `id` still runs.
    pub(crate) fn holds(&self, id: u64) -> bool {
        self.registry().contains_key(&id)
    }

    fn session(&self, id: u64) -> Option<Arc<Held>> {
        self.registry().get(&id).cloned()
    }

    /// Changes the size of terminal `id`; whether it exists.
    pub(crate) fn resize(&self, id: u64, columns: u16, rows: u16) -> bool {
        let Some(held) = self.session(id) else { return false };
        if let Some(session) = held.session.get() {
            session.resize(size(columns, rows));
        }
        true
    }

    /// Ends the program of terminal `id`; whether it exists. A closed session reports no end, so the server does.
    pub(crate) fn close(&self, id: u64) -> bool {
        let Some(held) = self.session(id) else { return false };
        if let Some(session) = held.session.get() {
            session.close();
        }
        if let Some(hub) = self.hub.upgrade() {
            self.ended(&hub, id, Ending::Unknown);
        }
        true
    }

    /// Turns `stream` into a view of terminal `terminal`, answering call `call` first; `early` is what the client sent
    /// right after its call. The view holds `seat` until its client goes.
    pub(crate) fn attach(
        &self,
        call: i64,
        terminal: u64,
        size: (u16, u16),
        (stream, seat): (UnixStream, Seat),
        early: Vec<u8>,
    ) -> io::Result<()> {
        let mut out = stream.try_clone()?;
        let Some(held) = self.session(terminal) else {
            let reason = format!("there is no terminal {terminal}");
            out.write_all(
                &Message::Reply {
                    id: call,
                    reply: Reply::refused_as(refusal::GONE, reason),
                }
                .to_frame()?,
            )?;
            return stream.shutdown(std::net::Shutdown::Both);
        };
        out.write_all(
            &Message::Reply {
                id: call,
                reply: Reply::Attached { protocol: PROTOCOL },
            }
            .to_frame()?,
        )?;
        let id = self.next_view.fetch_add(1, Ordering::Relaxed);
        let view = View::new(&self.account, stream.try_clone()?);
        {
            let mut relay = held.relay.lock_ignoring_poison();
            let mut first: Vec<u8> = relay.backlog.iter().copied().collect();
            if let Some(session) = held.session.get() {
                first.extend(session.input_modes().restoring());
            }
            view.offer(&Arc::from(first));
            relay.join(id, Arc::clone(&view));
        }
        self.account.relieve();
        if let Some(session) = held.session.get() {
            session.set_answers(false);
            redraw(session, size);
        }
        std::thread::Builder::new()
            .name("terminal-view-out".into())
            .spawn(move || send_out(&view, out))?;
        std::thread::Builder::new()
            .name("terminal-view-in".into())
            .spawn(move || {
                take_in(&held, id, stream, &early);
                drop(seat);
            })?;
        Ok(())
    }
}

/// Ids start at the server's start time, so an id a client kept from an earlier server never names a new terminal.
fn first_id() -> u64 {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
    millis.saturating_mul(1024).max(1)
}

fn options(spec: TerminalSpec, held: Weak<Held>) -> Options {
    let mut options = Options::new(&spec.cwd);
    options.program = match spec.program {
        TerminalProgram::LoginShell(shell) => Program::LoginShell(shell),
        TerminalProgram::Command { program, args } => Program::Command { program, args },
        TerminalProgram::Ssh(args) => Program::Ssh(args),
    };
    options.size = size(spec.columns, spec.rows);
    options.scrollback = spec.scrollback;
    if !spec.shell_integration {
        options.shell_integration = None;
    }
    options.ssh_integration = spec.ssh_integration;
    options.tap = Some(Tap::new(move |bytes| {
        if let Some(held) = held.upgrade() {
            held.relay.lock_ignoring_poison().hear(bytes);
        }
    }));
    options
}

fn size(columns: u16, rows: u16) -> Size {
    Size {
        columns: columns.max(1),
        lines: rows.max(1),
        ..Size::default()
    }
}

/// Sets the view's size by way of one row less, so the program hears of a change and draws its screen again even
/// where the size stays the same.
fn redraw(session: &Session, (columns, rows): (u16, u16)) {
    if rows > 1 {
        session.resize(size(columns, rows - 1));
    }
    session.resize(size(columns, rows));
}

fn send_out(view: &View, mut out: UnixStream) {
    while let Some(chunk) = view.next() {
        if out.write_all(&chunk).is_err() {
            break;
        }
    }
    view.let_go();
    let _ = out.shutdown(std::net::Shutdown::Both);
}

fn take_in(held: &Held, view: u64, mut stream: UnixStream, early: &[u8]) {
    let Some(session) = held.session.get() else { return };
    if !early.is_empty() {
        session.write(early.to_vec());
    }
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if let Some(bytes) = buffer.get(..read) {
                    session.write(bytes.to_vec());
                }
            }
        }
    }
    let gone = {
        let mut relay = held.relay.lock_ignoring_poison();
        let gone = relay.leave(view);
        if relay.views.is_empty() {
            session.set_answers(true);
        }
        gone
    };
    if let Some(gone) = gone {
        gone.let_go();
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

fn front(foreground: Foreground) -> TerminalFront {
    match foreground {
        Foreground::Agent(agent) => TerminalFront::Agent(agent.binary().to_string()),
        Foreground::Remote(name) => TerminalFront::Remote(name),
        Foreground::Shell(name) => TerminalFront::Shell(name),
        Foreground::Other(name) => TerminalFront::Other(name),
        Foreground::Unknown => TerminalFront::Unknown,
    }
}

fn foreground_name(foreground: Foreground) -> Option<String> {
    match foreground {
        Foreground::Agent(agent) => Some(format!("{agent:?}").to_lowercase()),
        Foreground::Remote(name) | Foreground::Shell(name) | Foreground::Other(name) => Some(name),
        Foreground::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_gets_a_number_every_client_reads_exactly() {
        assert!(first_id() < ide_core::json::LARGEST_NUMBER - (1 << 32));
    }

    #[test]
    fn a_view_joining_an_ended_terminal_is_let_go() {
        let account = Arc::new(Account::default());
        let mut relay = Relay::new(&account);
        let (stream, _client) = UnixStream::pair().unwrap();
        let early = View::new(&account, stream);
        relay.join(1, Arc::clone(&early));
        relay.hear(b"last words");
        relay.end();
        assert_eq!(
            early.next().as_deref(),
            Some(&b"last words"[..]),
            "what waited still goes out"
        );
        assert!(early.next().is_none(), "the view there at the end goes");
        let (stream, _client) = UnixStream::pair().unwrap();
        let late = View::new(&account, stream);
        relay.join(2, Arc::clone(&late));
        assert!(relay.views.is_empty());
        assert!(late.next().is_none(), "a late view's connection ends too");
        assert_eq!(account.bytes(), 0);
    }
}
