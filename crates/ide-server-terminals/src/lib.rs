//! The terminals the server holds (docs/phase-22.md, E290): each runs in a PTY of the server with its own emulator,
//! and every client view attached to it gets the raw output, beginning with what came before it attached.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use ide_core::system::Processes;
use ide_core::{Ending, LockIgnoringPoison, Spawner};
use ide_process::login_env::LoginEnv;
use ide_server_common::clients::Clients;
use ide_server_common::roster::Roster;
use ide_server_tabs::Tabs;
use ide_terminal::{Event as TerminalEvent, Foreground, InputModes, Options, Program, Session, Size, Tap};
use ide_thread::actor::Actor;
use ide_wire::{
    Event, OpenedTerminal, TerminalFront, TerminalInfo, TerminalList, TerminalProgram, TerminalSpec, frames,
};

mod heard;
mod sizes;
mod stream;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod views;

use sizes::Sizes;
pub use stream::{Asked, refuse};
use views::{Account, Chunk, View};

/// The output kept for a view that attaches later, about a screenful of history for a busy program.
const BACKLOG: usize = 2 * 1024 * 1024;
/// How long a line may go on after a cut of the output to be left out with it; a longer one is cut.
const LONG_LINE: usize = 64 * 1024;
/// How often the server looks what runs in front of its terminals.
const FRONT_CHECK: Duration = Duration::from_millis(250);

/// What the terminals reach of the server around them, which may go before their programs do.
pub trait Host: Send + Sync {
    fn terminals(&self) -> &Terminals;

    fn tabs(&self) -> &Tabs;

    fn connected(&self) -> &Clients;
}

/// The terminals of the server, until their programs end or a client closes them.
pub struct Terminals {
    host: Weak<dyn Host>,
    next: AtomicU64,
    next_view: AtomicU64,
    held: Mutex<HashMap<u64, Arc<Held>>>,
    environment: LoginEnv,
    watching: OnceLock<()>,
    account: Arc<Account>,
    listed: Roster<TerminalInfo>,
    /// Whether a title changed since the last look at the list.
    retitled: AtomicBool,
}

struct Held {
    session: OnceLock<Session>,
    /// The paired device it was opened for, whose revocation ends it.
    device: Option<String>,
    cwd: PathBuf,
    name: Option<String>,
    title: Mutex<String>,
    /// Taken before `relay`, never while that is held.
    sizes: Mutex<Sizes>,
    relay: Mutex<Relay>,
    front: Mutex<Option<(TerminalFront, bool)>>,
}

impl Held {
    fn sizes(&self) -> MutexGuard<'_, Sizes> {
        self.sizes.lock_ignoring_poison()
    }

    fn relay(&self) -> MutexGuard<'_, Relay> {
        self.relay.lock_ignoring_poison()
    }

    /// What runs in front as last seen, and whether it reads a password.
    fn front(&self) -> MutexGuard<'_, Option<(TerminalFront, bool)>> {
        self.front.lock_ignoring_poison()
    }

    /// Changes whose size counts, and the terminal's with it where that is another now.
    fn change_size(&self, change: impl FnOnce(&mut Sizes) -> Option<sizes::Cells>) {
        let mut sizes = self.sizes();
        let changed = change(&mut sizes);
        let Some(session) = self.session.get() else { return };
        session.set_answers(!sizes.plain_leads());
        if let Some((columns, rows)) = changed {
            // Before the program hears of it, so what it draws for the new size follows the news of that.
            self.relay().tell(frames::SIZE, &frames::of_size((columns, rows)));
            session.resize(size(columns, rows));
        }
    }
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
            Relay::finish(&view);
        } else {
            self.views.push((id, view));
        }
    }

    /// The terminal ended: its views send what waits for them and go, and one attaching late does not stay.
    fn end(&mut self) {
        self.ended = true;
        for (_, view) in self.views.drain(..) {
            Relay::finish(&view);
        }
    }

    fn finish(view: &View) {
        if view.is_framed() {
            view.offer(&Arc::from(frames::frames(frames::ENDED, b"")));
        }
        view.finish();
    }

    /// The last `most` bytes of the output, from the start of a line where that cuts it.
    fn recent(&self, most: usize) -> Vec<u8> {
        let cut = self.backlog.len().saturating_sub(most);
        if cut == 0 {
            return self.backlog.iter().copied().collect();
        }
        self.backlog
            .iter()
            .skip(self.line_end(cut).map_or(cut, |end| end + 1))
            .copied()
            .collect()
    }

    /// Where the line that `cut` falls into ends, unless it goes on for more than [`LONG_LINE`].
    fn line_end(&self, cut: usize) -> Option<usize> {
        let mut rest = self.backlog.iter().skip(cut).take(LONG_LINE);
        rest.position(|byte| *byte == b'\n').map(|at| cut + at)
    }

    /// Sends the framed views a frame of `kind`.
    fn tell(&mut self, kind: u8, payload: &[u8]) {
        let chunk: Chunk = Arc::from(frames::frames(kind, payload));
        self.views.retain(|(_, view)| !view.is_framed() || view.offer(&chunk));
        self.account.relieve();
    }

    /// Takes view `id` out, whose client went away.
    fn leave(&mut self, id: u64) -> Option<Arc<View>> {
        let at = self.views.iter().position(|(view, _)| *view == id)?;
        Some(self.views.remove(at).1)
    }

    fn hear(&mut self, bytes: &[u8]) {
        self.backlog.extend(bytes);
        if self.backlog.len() > BACKLOG {
            let cut = self.backlog.len() - BACKLOG;
            self.backlog.drain(..self.line_end(cut).unwrap_or(cut));
        }
        let any = |framed| self.views.iter().any(|(_, view)| view.is_framed() == framed);
        let plain: Option<Chunk> = any(false).then(|| Arc::from(bytes));
        let framed: Option<Chunk> = any(true).then(|| Arc::from(frames::frames(frames::OUTPUT, bytes)));
        self.views.retain(|(_, view)| {
            let chunk = if view.is_framed() { &framed } else { &plain };
            chunk.as_ref().is_none_or(|chunk| view.offer(chunk))
        });
        self.account.relieve();
    }
}

impl Terminals {
    pub fn new(host: Weak<dyn Host>) -> Terminals {
        Terminals {
            host,
            next: AtomicU64::new(first_id()),
            next_view: AtomicU64::new(1),
            held: Mutex::new(HashMap::new()),
            environment: LoginEnv::default(),
            watching: OnceLock::new(),
            account: Arc::new(Account::default()),
            listed: Roster::default(),
            retitled: AtomicBool::new(false),
        }
    }

    fn registry(&self) -> MutexGuard<'_, HashMap<u64, Arc<Held>>> {
        self.held.lock_ignoring_poison()
    }

    /// The running terminals by id, for a reader that inspects their processes, which may take long and must not hold up
    /// who opens, closes or types meanwhile.
    fn running(&self) -> Vec<(u64, Arc<Held>)> {
        let held = self.registry();
        held.iter().map(|(id, held)| (*id, Arc::clone(held))).collect()
    }

    /// Starts the terminal `spec` describes for `by`.
    pub fn open(&self, spec: TerminalSpec, by: &Actor) -> io::Result<OpenedTerminal> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let held = Arc::new(Held {
            session: OnceLock::new(),
            device: by.device.clone(),
            cwd: spec.cwd.clone(),
            name: spec.name.clone(),
            title: Mutex::new(String::new()),
            sizes: Mutex::new(Sizes::new((spec.columns.max(1), spec.rows.max(1)))),
            relay: Mutex::new(Relay::new(&self.account)),
            front: Mutex::new(None),
        });
        let environment = if spec.env.is_empty() {
            self.environment.get().to_vec()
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
        self.tell_changes();
        Ok(OpenedTerminal { id, pid })
    }

    /// Tells the clients where the list shows something else than they know.
    fn tell_changes(&self) {
        self.tell_revision(self.listed.look(|| self.list()));
    }

    fn tell_revision(&self, news: Option<u64>) {
        if let (Some(revision), Some(host)) = (news, self.host.upgrade()) {
            host.connected().broadcast(&Event::TerminalsChanged { revision });
        }
    }

    /// The list for a client that asks for it.
    pub fn asked(&self) -> TerminalList {
        let (revision, terminals, news) = self.listed.ask(|| self.list());
        self.tell_revision(news);
        TerminalList { revision, terminals }
    }

    /// Starts, once, the thread that tells the clients when what runs in front of a terminal changes.
    fn watch_fronts(&self) {
        if self.watching.set(()).is_err() {
            return;
        }
        let host = Weak::clone(&self.host);
        let spawned = std::thread::Builder::new()
            .name("terminal-fronts".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(FRONT_CHECK);
                    let Some(host) = host.upgrade() else { return };
                    let terminals = host.terminals();
                    let changes = terminals.front_changes();
                    if terminals.retitled.swap(false, Ordering::Relaxed) || !changes.is_empty() {
                        terminals.tell_changes();
                    }
                    for event in changes {
                        host.connected().broadcast(&event);
                    }
                }
            });
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("cannot start the terminal watch: {error}"));
        }
    }

    fn front_changes(&self) -> Vec<Event> {
        let mut changes = Vec::new();
        let running = self.running();
        if running.is_empty() {
            return changes;
        }
        let processes = Processes::now();
        for (id, held) in running {
            let Some(session) = held.session.get() else { continue };
            let now = (front(session.foreground_among(&processes)), session.reads_password());
            if held.front().replace(now.clone()).as_ref() == Some(&now) {
                continue;
            }
            let (front, password) = now;
            held.relay().tell(frames::FRONT, &in_front(&front, password));
            changes.push(Event::TerminalFront {
                id,
                front,
                password,
                pid: session.pid(),
            });
        }
        changes
    }

    /// What runs in front of every terminal, as last seen, for a client that just finished its handshake.
    pub fn fronts(&self) -> Vec<Event> {
        let held = self.registry();
        held.iter()
            .filter_map(|(id, held)| {
                let (front, password) = held.front().clone()?;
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
        let host = Weak::clone(&self.host);
        move |event| match event {
            TerminalEvent::Title(title) => {
                if let Some(held) = held.upgrade() {
                    *held.title.lock_ignoring_poison() = title.unwrap_or_default();
                }
                if let Some(host) = host.upgrade() {
                    host.terminals().retitled.store(true, Ordering::Relaxed);
                }
            }
            TerminalEvent::Exited(ending) => {
                if let Some(host) = host.upgrade() {
                    host.terminals().ended(&*host, id, ending);
                }
            }
            _ => {}
        }
    }

    fn ended(&self, host: &dyn Host, id: u64, ending: Ending) {
        let Some(held) = self.registry().remove(&id) else {
            return;
        };
        held.relay().end();
        let code = match ending {
            Ending::Code(code) => Some(code),
            Ending::Signal(_) | Ending::Unknown => None,
        };
        host.tabs().terminal_ended(id);
        host.connected().broadcast(&Event::TerminalEnded { id, code });
        self.tell_changes();
    }

    /// Holds the capture of the login shell's environment, and with it each start of a terminal that needs it, until the
    /// returned sender is dropped.
    #[cfg(any(test, feature = "testing"))]
    pub fn hold_environment(&self) -> std::sync::mpsc::Sender<()> {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started, running) = std::sync::mpsc::channel();
        let host = Weak::clone(&self.host);
        std::thread::spawn(move || {
            let Some(host) = host.upgrade() else { return };
            host.terminals().environment.get_with(std::time::Instant::now(), || {
                let _ = started.send(());
                let _ = gate.recv();
                Ok(vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())])
            });
        });
        let runs = running.recv_timeout(Duration::from_secs(10)).is_ok();
        assert!(runs, "the capture runs");
        release
    }

    pub fn list(&self) -> Vec<TerminalInfo> {
        let processes = Processes::now();
        self.list_by(|id, held| info(id, held, &processes))
    }

    /// The list with what `info` tells of each terminal, asked while the terminals are free for every other use.
    fn list_by(&self, info: impl Fn(u64, &Held) -> Option<TerminalInfo>) -> Vec<TerminalInfo> {
        let mut infos: Vec<TerminalInfo> = (self.running().into_iter())
            .filter_map(|(id, held)| info(id, &held))
            .collect();
        infos.sort_by_key(|info| info.id);
        infos
    }

    /// The coding agents that run in front of the terminals, by name.
    pub fn agents_in_front(&self) -> Vec<String> {
        let processes = Processes::now();
        (self.running().into_iter())
            .filter_map(|(_, held)| match held.session.get()?.foreground_among(&processes) {
                Foreground::Agent(agent) => Some(format!("{agent:?}")),
                _ => None,
            })
            .collect()
    }

    /// The last `rows` rows of terminal `id` up to its cursor, at most `bytes`, with its title and the program that
    /// runs in front, `None` while the shell waits; `None` when it is gone. The iPhone reads terminals so.
    pub fn tail(&self, id: u64, rows: usize, bytes: usize) -> Option<(String, Vec<String>, Option<String>)> {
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
    pub fn type_bytes(&self, id: u64, bytes: &[u8]) -> bool {
        let Some(held) = self.session(id) else { return false };
        let Some(session) = held.session.get() else {
            return false;
        };
        session.write(bytes.to_vec());
        true
    }

    /// Types into terminal `id` what `bytes` makes for the modes its program reads its input in; whether it exists.
    pub fn type_for_modes(&self, id: u64, bytes: impl FnOnce(&InputModes) -> Vec<u8>) -> bool {
        let modes = self
            .session(id)
            .and_then(|held| Some(held.session.get()?.input_modes()));
        modes.is_some_and(|modes| self.type_bytes(id, &bytes(&modes)))
    }

    /// The folder terminal `id` was started in.
    pub fn folder(&self, id: u64) -> Option<PathBuf> {
        Some(self.session(id)?.cwd.clone())
    }

    /// Whether terminal `id` still runs.
    pub fn holds(&self, id: u64) -> bool {
        self.registry().contains_key(&id)
    }

    fn session(&self, id: u64) -> Option<Arc<Held>> {
        self.registry().get(&id).cloned()
    }

    /// Changes the size of terminal `id`, once a framed view that sets it is done with it; whether it exists.
    pub fn resize(&self, id: u64, columns: u16, rows: u16) -> bool {
        let Some(held) = self.session(id) else { return false };
        held.change_size(|sizes| sizes.asked((columns, rows)));
        true
    }

    /// Ends the terminals opened for paired device `device`, whose access was taken.
    pub fn close_of(&self, device: &str) {
        let its = |held: &Held| held.device.as_deref() == Some(device);
        let ids: Vec<u64> = (self.registry().iter())
            .filter_map(|(id, held)| its(held).then_some(*id))
            .collect();
        for id in ids {
            self.close(id);
        }
    }

    /// Ends the program of terminal `id`; whether it exists. A closed session reports no end, so the server does.
    pub fn close(&self, id: u64) -> bool {
        let Some(held) = self.session(id) else { return false };
        if let Some(session) = held.session.get() {
            session.close();
        }
        if let Some(host) = self.host.upgrade() {
            self.ended(&*host, id, Ending::Unknown);
        }
        true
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
            held.relay().hear(bytes);
        }
    }));
    options
}

/// What the list tells of the terminal `held`; `None` while its program starts.
fn info(id: u64, held: &Held, processes: &Processes) -> Option<TerminalInfo> {
    let session = held.session.get()?;
    Some(TerminalInfo {
        id,
        cwd: held.cwd.clone(),
        title: held.title.lock_ignoring_poison().clone(),
        front: front(session.foreground_among(processes)),
        password: session.reads_password(),
        running: session.is_running(),
        name: held.name.clone(),
        pid: session.pid(),
    })
}

/// The payload that says what runs in front.
fn in_front(front: &TerminalFront, password: bool) -> Vec<u8> {
    let front = front.clone();
    serde_json::to_vec(&frames::InFront { front, password }).unwrap_or_default()
}

fn size(columns: u16, rows: u16) -> Size {
    Size {
        columns: columns.max(1),
        lines: rows.max(1),
        ..Size::default()
    }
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
    use std::os::unix::net::UnixStream;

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
        let early = View::new(&account, stream, false);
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
        let late = View::new(&account, stream, false);
        relay.join(2, Arc::clone(&late));
        assert!(relay.views.is_empty());
        assert!(late.next().is_none(), "a late view's connection ends too");
        assert_eq!(account.bytes(), 0);
    }

    #[test]
    fn a_list_that_waits_for_a_terminal_holds_up_no_other_use_of_the_terminals() {
        let hub = testing::Server::new();
        let dir = ide_core::testing::Scratch::new("terminals-list");
        let opened = (hub.terminals())
            .open(
                TerminalSpec {
                    program: TerminalProgram::Command {
                        program: "/bin/cat".into(),
                        args: Vec::new(),
                    },
                    cwd: dir.path().to_path_buf(),
                    columns: 80,
                    rows: 24,
                    env: vec![("PATH".into(), "/usr/bin:/bin".into())],
                    shell_integration: false,
                    ssh_integration: false,
                    scrollback: 100,
                    name: None,
                },
                &Actor::of(ide_thread::actor::LOCAL),
            )
            .unwrap();
        let free = std::cell::Cell::new(false);
        let list = hub.terminals().list_by(|id, held| {
            free.set(hub.terminals().held.try_lock().is_ok());
            info(id, held, &Processes::now())
        });
        assert_eq!(list.len(), 1);
        assert!(free.get(), "a terminal that answers late would hold up the others");
        hub.terminals().close(opened.id);
    }

    fn waiting(view: &View) -> Vec<(u8, Vec<u8>)> {
        let mut all = Vec::new();
        while view.waiting() > 0 {
            all.extend(view.next().unwrap().iter());
        }
        let mut all = &all[..];
        std::iter::from_fn(|| frames::read(&mut all).unwrap()).collect()
    }

    #[test]
    fn a_framed_view_hears_the_output_the_news_and_the_end_in_order_and_a_plain_one_only_bytes() {
        let account = Arc::new(Account::default());
        let mut relay = Relay::new(&account);
        let (stream, _client) = UnixStream::pair().unwrap();
        let framed = View::new(&account, stream, true);
        let (stream, _other) = UnixStream::pair().unwrap();
        let plain = View::new(&account, stream, false);
        relay.join(1, Arc::clone(&framed));
        relay.join(2, Arc::clone(&plain));
        relay.hear(b"ls");
        relay.tell(frames::SIZE, &frames::of_size((48, 30)));
        relay.hear(b"dir");
        relay.end();
        assert_eq!(
            waiting(&framed),
            [
                (frames::OUTPUT, b"ls".to_vec()),
                (frames::SIZE, vec![0, 48, 0, 30]),
                (frames::OUTPUT, b"dir".to_vec()),
                (frames::ENDED, Vec::new()),
            ]
        );
        assert_eq!(plain.next().as_deref(), Some(&b"ls"[..]));
        assert_eq!(plain.next().as_deref(), Some(&b"dir"[..]));
        assert!(plain.next().is_none() && framed.next().is_none());
        assert_eq!(account.bytes(), 0);
    }

    #[test]
    fn output_without_a_line_break_keeps_its_latest_part_beyond_the_backlog() {
        let mut relay = Relay::new(&Arc::new(Account::default()));
        relay.hear(b"$ dashboard\n");
        relay.hear(&vec![b'x'; BACKLOG]);
        assert_eq!(relay.recent(usize::MAX).len(), BACKLOG);
        relay.hear(b"\ndone");
        assert_eq!(
            relay.recent(usize::MAX).len(),
            BACKLOG,
            "a line break at the end of a long line does not take the line along"
        );
    }

    #[test]
    fn a_short_history_begins_with_a_line() {
        let mut relay = Relay::new(&Arc::new(Account::default()));
        relay.hear(b"first\nsecond\nthird");
        assert_eq!(relay.recent(usize::MAX), b"first\nsecond\nthird");
        assert_eq!(relay.recent(9), b"third");
        assert_eq!(relay.recent(3), b"ird", "a line longer than that is cut");
        assert!(relay.recent(0).is_empty());
    }
}
