//! The reader thread: the gather stage's batches of PTY output into the emulator and the scanner, typed input and the
//! emulator's replies out.
//!
//! The thread reserves the screen for a batch and parses all of it under one hold of the lock, then runs the batch
//! through `Scanner`, which needs the raw bytes for OSC 7, OSC 133 and server addresses, without it; the
//! batch's marks go to the owner together once it is parsed. Reading the PTY is the gather stage's (`gather.rs`), so
//! the program writes on while a batch is parsed and scanned. A read or decode the graphics protocols wait for runs on
//! a lane (`loads.rs`); until it is done, the output after it stays with the gather stage and, beyond its ring, in the
//! PTY.

use base64::Engine as _;
use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::num::NonZeroUsize;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use ide_core::LockIgnoringPoison;
use std::time::Instant;

use ide_core::diag::report;
use ide_core::{Ending, ProcessId, Spawner};
use ide_vt::Scanner;
use polling::{Event as Interest, Events, Poller};

use crate::event::{Clipboard, Event};
use crate::gather::{Batch, Gather};
use crate::loads::Loads;
use crate::pty::Pty;
use crate::screen_lock::FairMutex;
use crate::shared::{Input, Shared, ViewUpdate};

/// What is reported when a terminal ends because its reader cannot go on, not because its program did.
const READING: &str = "watching a terminal's program";

/// The keys the poller reports the PTY and the program's end under.
const PTY_KEY: usize = 0;
const CHILD_KEY: usize = 1;

/// How long the reader waits for the program's last output after it ended.
const LAST_WORDS: std::time::Duration = std::time::Duration::from_millis(200);
/// The longest it waits while output the gather stage has not read yet still lies in the PTY, as when the system did
/// not run the stage for a while.
const LAST_WORDS_AT_MOST: std::time::Duration = std::time::Duration::from_secs(2);
/// How long it still reads once the terminal's side is released, as a job left in the background may write forever.
const LEFT_BEHIND_AT_MOST: std::time::Duration = std::time::Duration::from_secs(2);
/// How soon the reader asks again for the status of a program the kernel reported ended: macOS posts the exit to
/// kqueue before the process can be waited for, and the one-shot filter does not fire a second time.
const REAP_AGAIN: std::time::Duration = std::time::Duration::from_millis(1);

/// The longest a synchronized update (mode 2026) holds the screen back.
const SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(150);

/// How a program ends a synchronized update, and how it begins one.
const UPDATE_END: &[u8] = b"\x1b[?2026l";
const UPDATE_BEGIN: &[u8] = b"\x1b[?2026h";

/// The longest output the program is still writing waits to be shown, so a screen it redraws does not show half done.
const UNSETTLED: std::time::Duration = std::time::Duration::from_millis(8);

/// How long the program has to be quiet before the history is packed.
const IDLE: std::time::Duration = std::time::Duration::from_secs(1);

/// How many history rows one step packs, while idle or amid output that does not pause; about a millisecond under the
/// lock, so a keystroke's echo barely waits.
const PACK_STEP: usize = 2000;

/// Writes waiting for the PTY beyond which the emulator's answers to the program are dropped: a program that leaves
/// this many unread does not read its input, and output asking for answers would otherwise grow the queue without end.
const MAX_QUEUED_WRITES: usize = 4096;

/// The reader thread's state.
pub(crate) struct Reader {
    pty: Pty,
    shared: Arc<Shared>,
    inbox: Receiver<Input>,
    poller: Arc<Poller>,
    scanner: Scanner,
    /// Packing the history since the program went quiet freed memory, which goes back to macOS once it is done.
    packed: bool,
    pending: VecDeque<Vec<u8>>,
    written: usize,
    /// Since when the program has been quiet, while there may be history left to pack.
    quiet_since: Option<Instant>,
    /// When parsed output that came amid a burst is shown at the latest.
    show_by: Option<Instant>,
    /// The last bytes parsed, fewer than `UPDATE_END` has, whose rest may start the next batch.
    tail: Vec<u8>,
    gather: Option<Gather>,
    /// The gather stage reported the PTY closed, so no output follows.
    closed: bool,
    loads: Loads,
}

/// What ending a session does even where its threads panicked: the owner hears once that it ended, and the supervisor
/// forgets the program, as it would otherwise try to end it again when the app quits.
struct Farewell {
    shared: Arc<Shared>,
    spawner: Arc<dyn Spawner>,
    process: ProcessId,
    said: bool,
}

impl Farewell {
    fn say(&mut self, ending: Ending) {
        if std::mem::replace(&mut self.said, true) {
            return;
        }
        self.shared.running.store(false, std::sync::atomic::Ordering::Release);
        // A renderer's sink runs here, which must not keep the owner from hearing of the end.
        let _ = ide_core::lane::contained(|| self.shared.wake());
        self.shared.emit(Event::Exited(ending));
    }
}

impl Drop for Farewell {
    fn drop(&mut self) {
        self.say(Ending::Unknown);
        self.spawner.forget(self.process);
    }
}

impl Reader {
    pub(crate) fn new(pty: Pty, shared: Arc<Shared>, inbox: Receiver<Input>, poller: Arc<Poller>) -> Reader {
        Reader {
            pty,
            shared,
            inbox,
            loads: Loads::new(Arc::clone(&poller)),
            poller,
            scanner: Scanner::new(),
            packed: false,
            pending: VecDeque::new(),
            written: 0,
            quiet_since: None,
            show_by: None,
            tail: Vec::new(),
            gather: None,
            closed: false,
        }
    }

    /// Runs the reader on a thread of its own until the program ends, then reports that and forgets it; also where
    /// the reader or the gather stage panicked.
    pub(crate) fn start(self, spawner: Arc<dyn Spawner>, process: ProcessId) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("terminal-reader".into())
            .spawn(move || {
                ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                let mut farewell = Farewell {
                    shared: Arc::clone(&self.shared),
                    spawner,
                    process,
                    said: false,
                };
                let mut reader = self;
                let status = ide_core::lane::contained(|| reader.serve()).unwrap_or_else(|| {
                    ide_core::diag::report("a terminal's reader thread", "it panicked, so the session ends");
                    None
                });
                if ide_core::lane::contained(|| reader.finish(status, &mut farewell)).is_none() {
                    ide_core::diag::report("ending a terminal session", "it panicked");
                }
            })
            .map(drop)
    }

    fn serve(&mut self) -> Option<ExitStatus> {
        let mut interest = Interest::none(PTY_KEY);
        let mut ended_early = match self.pty.register(&self.poller, interest, CHILD_KEY) {
            Ok(watched) => !watched,
            Err(error) => {
                report(READING, error);
                self.pty.deregister(&self.poller);
                return None;
            }
        };
        match Gather::start(self.pty.file(), Arc::clone(&self.poller)) {
            Ok(gather) => self.gather = Some(gather),
            Err(error) => {
                report(READING, error);
                return None;
            }
        }
        let mut events = Events::with_capacity(NonZeroUsize::MIN.saturating_add(15));
        let mut registered = (interest.readable, interest.writable);
        let mut ended = false;
        let status = loop {
            let timeout = self.timeout(ended);
            events.clear();
            let waited = self.poller.wait(&mut events, timeout);
            if let Some(gather) = &self.gather {
                gather.awake();
            }
            if let Err(error) = waited {
                if error.kind() == ErrorKind::Interrupted {
                    continue;
                }
                report(READING, error);
                break None;
            }
            self.serve_owner();
            self.settle_loads();
            self.serve_timers();
            let mut exited = None;
            ended |= std::mem::take(&mut ended_early) || events.iter().any(|event| event.key == CHILD_KEY);
            if ended {
                exited = match self.pty.exit_status() {
                    Ok(status) => status.map(Some),
                    Err(error) => {
                        report("asking how a terminal's program ended", error);
                        Some(None)
                    }
                };
            }
            self.take_batches();
            if let Some(status) = exited {
                // The program's last words may still be in the PTY: the stage hands them over until it is closed.
                self.take_last_words();
                break status;
            }
            if self.gather.as_ref().is_some_and(Gather::broken) {
                break None;
            }
            self.flush();
            interest.writable = !self.pending.is_empty();
            if (interest.readable, interest.writable) != registered {
                registered = (interest.readable, interest.writable);
                if let Err(error) = self.pty.reregister(&self.poller, interest) {
                    report(READING, error);
                    break None;
                }
            }
        };
        self.pty.deregister(&self.poller);
        status
    }

    /// How long the poller may wait: until the next deadline, at once while a batch waits to be parsed.
    fn timeout(&mut self, ended: bool) -> Option<std::time::Duration> {
        let (sync, frame) = {
            let own = self.shared.own.lock();
            (own.sync_since.map(|since| since + SYNC_TIMEOUT), own.next_animation())
        };
        let packing = self.quiet_since.map(|since| since + IDLE);
        let wake_at = [sync, packing, self.show_by, frame, self.loads.deadline()]
            .into_iter()
            .flatten()
            .min();
        let mut timeout = wake_at.map(|at| at.saturating_duration_since(Instant::now()));
        // While a load is waited for, batches stay with the gather stage, which then need not wake the reader.
        if !self.loads.waiting() && self.gather.as_ref().is_some_and(|gather| !gather.may_sleep()) {
            timeout = Some(std::time::Duration::ZERO);
        }
        if ended {
            timeout = Some(timeout.map_or(REAP_AGAIN, |timeout| timeout.min(REAP_AGAIN)));
        }
        timeout
    }

    /// What the owner asked for meanwhile: a size, a frame, and input.
    fn serve_owner(&mut self) {
        let update = std::mem::take(&mut *self.shared.view_update.lock_ignoring_poison());
        self.apply_view_update(update);
        self.serve_input();
    }

    /// Hands what the owner sent to the program, and brings the view back to the live screen after what the user
    /// typed.
    fn serve_input(&mut self) {
        let Ok(input) = self.inbox.try_recv() else {
            return;
        };
        let mut typed = false;
        for input in std::iter::once(input).chain(self.inbox.try_iter()) {
            typed |= input.typed;
            self.pending.push_back(input.bytes);
        }
        // Give fresh input to the program before parsing a backlog or packing scrollback.
        self.flush();
        if typed && self.shared.show_live_screen(&mut self.shared.own.lock()) {
            self.show();
        }
    }

    /// The synchronized update's end, a frame of output that came amid a burst, packing and animation, where due.
    fn serve_timers(&mut self) {
        let now = Instant::now();
        let (sync_over, animated, shed) = {
            let mut own = self.shared.own.lock();
            let sync_over = own.sync_since.is_some_and(|since| now >= since + SYNC_TIMEOUT);
            let due = own.next_animation().is_some_and(|at| now >= at);
            let animated = due && own.terminal.animate(now);
            (sync_over, animated, own.terminal.keep_image_budget())
        };
        if sync_over {
            self.end_synchronized_update();
        }
        if self.show_by.is_some_and(|at| now >= at) {
            self.show_by = None;
            self.show();
        }
        if self.quiet_since.is_some_and(|since| now >= since + IDLE) {
            self.pack_history();
        }
        if animated || shed {
            self.show();
        }
        // The frame asked for amid a synchronized update is built once that ends.
        if !self.synchronizing() && self.shared.publisher.take_wanted() {
            self.shared.publish();
            self.shared.redraw();
        }
    }

    /// Whether a synchronized update holds the screen back now.
    fn synchronizing(&self) -> bool {
        let since = self.shared.own.lock().sync_since;
        since.is_some_and(|since| since.elapsed() < SYNC_TIMEOUT)
    }

    /// Shows the screen as it is, unless a synchronized update holds it back, whose end shows it; a renderer that has
    /// no frame yet gets its first one all the same.
    fn show(&self) {
        let publisher = &self.shared.publisher;
        if !self.synchronizing() || (publisher.has_sink() && publisher.latest().is_none()) {
            self.shared.wake();
        }
    }

    fn apply_view_update(&self, update: ViewUpdate) {
        if let Some(size) = update.resize {
            self.shared.resize(size, self.pty.file());
        }
        if update.scroll != 0 {
            self.shared.scroll(crate::shown::Scroll::Lines(update.scroll));
        }
        if update.frame {
            self.show();
        }
    }

    /// Parses a burst before servicing the next owner update, even while the PTY keeps refilling the ring.
    fn take_batches(&mut self) {
        for _ in 0..crate::gather::BUFFERS {
            if self.loads.waiting() {
                return;
            }
            let Some(batch) = self.gather.as_ref().and_then(Gather::try_next) else {
                return;
            };
            match batch {
                Batch::Bytes { bytes, settled } => {
                    self.consume(&bytes, settled);
                    if let Some(gather) = &self.gather {
                        gather.give_back(bytes);
                    }
                }
                Batch::Closed => {
                    self.closed = true;
                    return;
                }
            }
            // A key typed meanwhile goes out before the next batch, not after the burst.
            self.serve_input();
        }
    }

    /// Parses what the gather stage still drains after the program ended, until the PTY closes or stays quiet or
    /// `LEFT_BEHIND_AT_MOST` passed.
    fn take_last_words(&mut self) {
        let started = Instant::now();
        let mut read_until: Option<Instant> = None;
        loop {
            if self.loads.waiting() {
                let paused = Instant::now();
                self.loads.wait();
                self.settle_loads();
                // Output read before the load is still to be parsed after it.
                read_until = read_until.map(|until| until + paused.elapsed());
                continue;
            }
            if self.closed || read_until.is_some_and(|until| Instant::now() >= until) {
                return;
            }
            // The terminal's side closes once the stage has read what lies in the PTY, so nothing is dropped and the
            // stage sees the end unless a program the ended one left behind still holds it.
            if !crate::sys::wait_readable(self.pty.file(), 0) || started.elapsed() >= LAST_WORDS_AT_MOST {
                self.pty.release();
                read_until.get_or_insert_with(|| Instant::now() + LEFT_BEHIND_AT_MOST);
            }
            let Some(batch) = self.gather.as_ref().map(|gather| gather.next_within(LAST_WORDS)) else {
                return;
            };
            match batch {
                Some(Batch::Bytes { bytes, settled }) => {
                    self.consume(&bytes, settled);
                    if let Some(gather) = &self.gather {
                        gather.give_back(bytes);
                    }
                }
                Some(Batch::Closed) => self.closed = true,
                None if self.pty.holds_slave() => {}
                None => return,
            }
        }
    }

    fn finish(mut self, status: Option<ExitStatus>, farewell: &mut Farewell) {
        let ending = match status {
            Some(status) => match (status.code(), status.signal()) {
                (Some(code), _) => Ending::Code(code),
                (None, Some(signal)) => Ending::Signal(signal),
                (None, None) => Ending::Unknown,
            },
            None => Ending::Unknown,
        };
        if let Some(gather) = self.gather.take() {
            gather.stop();
        }
        loop {
            let mut pending = self.shared.view_update.lock_ignoring_poison();
            if !pending.frame {
                self.shared.running.store(false, std::sync::atomic::Ordering::Release);
                break;
            }
            let update = std::mem::take(&mut *pending);
            drop(pending);
            self.apply_view_update(update);
        }
        farewell.say(ending);
        // Dropping the PTY hangs up and waits for the program, which has ended already unless reading failed.
        drop(self.pty);
    }

    /// Parses a batch of output into the screen, also showing the last whole frame in it where another synchronized
    /// update begins after that, so a program that redraws without a pause still shows; shows it once the program paused or `UNSETTLED` passed, then scans it
    /// for the marks, which the frame need not wait for.
    fn consume(&mut self, bytes: &[u8], settled: bool) {
        let shared = Arc::clone(&self.shared);
        if let Some(tap) = &shared.tap
            && !bytes.is_empty()
        {
            tap.hear(bytes);
        }
        // Output outside an update is not searched, so that a flood of it costs nothing more.
        let whole = if shared.own.lock().sync_since.is_some() {
            whole_frame(&self.tail, bytes)
        } else {
            0
        };
        if whole > 0 {
            parse_locked(&shared.own, &bytes[..whole]);
            self.parsed(true);
        }
        parse_locked(&shared.own, &bytes[whole..]);
        keep_tail(&mut self.tail, bytes);
        if !bytes.is_empty() {
            self.quiet_since = Some(Instant::now());
            self.parsed(settled);
            self.pack_backlog();
        }
        self.scanner.feed(bytes);
        self.report_marks();
    }

    /// What follows output parsed into the screen: the loads it asked for started, its modes published, and the screen
    /// shown unless a synchronized update or the burst it came in holds it back.
    fn parsed(&mut self, settled: bool) {
        let show = {
            let mut own = self.shared.own.lock();
            self.loads.start(&mut own.terminal);
            self.shared.publish_modes(&own);
            if let Some(gather) = &self.gather {
                gather.set_full_screen(own.terminal.modes().contains(ide_vt::term::Modes::ALT_SCREEN));
            }
            if own.terminal.modes().contains(ide_vt::term::Modes::SYNC) {
                let since = *own.sync_since.get_or_insert_with(Instant::now);
                let over = since.elapsed() >= SYNC_TIMEOUT;
                if over {
                    own.end_synchronized_update();
                }
                over
            } else {
                own.sync_since = None;
                true
            }
        };
        if show && settled {
            self.show_by = None;
            self.shared.wake();
        } else if show {
            self.show_by.get_or_insert_with(|| Instant::now() + UNSETTLED);
        } else {
            self.show_by = None;
        }
        self.dispatch();
    }

    /// Hands the screen what came back for the load its output waits for, or gives that load up, and goes on with the
    /// output held after it.
    fn settle_loads(&mut self) {
        if !self.loads.waiting() {
            return;
        }
        let moved = self.loads.settle(&mut self.shared.own.lock().terminal);
        if moved {
            self.quiet_since = Some(Instant::now());
            self.parsed(true);
            self.report_marks();
        }
    }

    /// Packs the history amid output that does not pause once it left many rows open, a step for each hold of the
    /// lock, so a flood is bounded in memory as well.
    fn pack_backlog(&mut self) {
        while self.shared.own.lock().terminal.pack_backlog(PACK_STEP) > 0 {
            self.packed = true;
        }
    }

    /// Packs a step of the history; once nothing is left, waits for the program's next output.
    fn pack_history(&mut self) {
        if self.shared.own.lock().terminal.pack_history(PACK_STEP) > 0 {
            self.packed = true;
            return;
        }
        if std::mem::take(&mut self.packed) {
            ide_core::memory::give_back_soon();
        }
        self.quiet_since = None;
    }

    fn end_synchronized_update(&mut self) {
        self.shared.own.lock().end_synchronized_update();
        self.shared.wake();
        self.dispatch();
    }

    /// Acts on what the emulator reported while the screen was locked.
    fn dispatch(&mut self) {
        let reported = self.shared.own.lock().terminal.take_events();
        for event in coalesce(reported) {
            self.on_own_event(event);
        }
    }

    /// Hands the owner the scanner's marks in one event, once no load holds back the output they came with.
    fn report_marks(&mut self) {
        if self.loads.waiting() {
            return;
        }
        let marks = crate::event::net(self.scanner.take_events());
        if !marks.is_empty() {
            self.shared.emit(Event::Marks(marks));
        }
    }

    fn on_own_event(&mut self, event: ide_vt::Event) {
        match event {
            ide_vt::Event::Reply(bytes) => self.answer(bytes),
            ide_vt::Event::Title(title) => self.shared.emit(Event::Title(title)),
            ide_vt::Event::Bell => self.shared.emit(Event::Bell),
            ide_vt::Event::ClipboardStore(target, text) => self.shared.emit(Event::ClipboardStore {
                clipboard: clipboard(target),
                text,
            }),
            ide_vt::Event::ClipboardLoad(target, terminator) => {
                let reply: crate::shared::ClipboardReply = Arc::new(move |text: &str| {
                    format!(
                        "\x1b]52;{};{}{terminator}",
                        char::from(target),
                        base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
                    )
                });
                *self.shared.clipboard_reply.lock_ignoring_poison() = Some(reply);
                self.shared.emit(Event::ClipboardLoad(clipboard(target)));
            }
            ide_vt::Event::Notification(notification) => self.shared.emit(Event::Notification(notification)),
            ide_vt::Event::NotificationClose(id) => self.shared.emit(Event::NotificationClose(id)),
            ide_vt::Event::NotificationsAlive(id) => self.shared.emit(Event::NotificationsAlive(id)),
            ide_vt::Event::ProgramStatus(records) => self.shared.emit(Event::ProgramStatus(records)),
            ide_vt::Event::TextAreaSizeRequest => {
                let (width, height) = self.shared.size.lock_ignoring_poison().pixels();
                self.answer(format!("\x1b[4;{height};{width}t").into_bytes());
            }
        }
    }

    /// Queues the emulator's answer to the program.
    fn answer(&mut self, bytes: Vec<u8>) {
        if self.shared.answers.load(std::sync::atomic::Ordering::Acquire) && self.pending.len() < MAX_QUEUED_WRITES {
            self.pending.push_back(bytes);
        }
    }

    /// Writes as much pending input as the PTY takes without blocking.
    fn flush(&mut self) {
        while let Some(front) = self.pending.front() {
            match self.pty.file().write(&front[self.written..]) {
                Ok(0) => break,
                Ok(count) => {
                    self.written += count;
                    if self.written >= front.len() {
                        self.pending.pop_front();
                        self.written = 0;
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) => {
                    // EIO once the other side is gone.
                    if error.raw_os_error() != Some(libc::EIO) {
                        report("sending input to a terminal's program", error);
                    }
                    self.pending.clear();
                    self.written = 0;
                }
            }
        }
    }
}

/// How many of `bytes`, which follow `tail`, to parse and show before the rest: up to the end of their last
/// synchronized update where another begins after it, else none.
fn whole_frame(tail: &[u8], bytes: &[u8]) -> usize {
    let begins = |from: usize| last_of(UPDATE_BEGIN, &bytes[from..]).is_some();
    let end = last_of(UPDATE_END, bytes).map(|at| at + UPDATE_END.len());
    let end = end.or_else(|| {
        (1..UPDATE_END.len())
            .find(|&cut| tail.ends_with(&UPDATE_END[..cut]) && bytes.starts_with(&UPDATE_END[cut..]))
            .map(|cut| UPDATE_END.len() - cut)
    });
    end.filter(|&end| begins(end)).unwrap_or(0)
}

/// Where the last `wanted`, a control sequence, starts in `bytes`.
fn last_of(wanted: &[u8], bytes: &[u8]) -> Option<usize> {
    let mut end = bytes.len();
    while let Some(at) = bytes[..end].iter().rposition(|&byte| byte == b'\x1b') {
        if bytes[at..].starts_with(wanted) {
            return Some(at);
        }
        end = at;
    }
    None
}

/// Keeps in `tail` the last bytes parsed once `bytes` followed it.
fn keep_tail(tail: &mut Vec<u8>, bytes: &[u8]) {
    let most = UPDATE_END.len() - 1;
    tail.extend_from_slice(&bytes[bytes.len().saturating_sub(most)..]);
    tail.drain(..tail.len().saturating_sub(most));
}

fn clipboard(target: u8) -> Clipboard {
    if target == b'c' {
        Clipboard::Clipboard
    } else {
        Clipboard::Selection
    }
}

/// What the emulator reported while parsing one read of the output, without what a later report of the same read
/// makes moot: the bells after the first, every title but the last, and every write to a clipboard but the last one
/// to it unless the program also asked to read one. Output that repeats these would otherwise send the main thread
/// one event apiece.
fn coalesce(reported: Vec<ide_vt::Event>) -> Vec<ide_vt::Event> {
    use ide_vt::Event as TermEvent;
    let reads = reported
        .iter()
        .any(|event| matches!(event, TermEvent::ClipboardLoad(..)));
    let mut later_title = false;
    let mut later_status = false;
    let mut later_stores: Vec<Clipboard> = Vec::new();
    let mut kept = Vec::with_capacity(reported.len());
    for event in reported.into_iter().rev() {
        let moot = match &event {
            TermEvent::Title(_) => std::mem::replace(&mut later_title, true),
            TermEvent::ProgramStatus(_) => std::mem::replace(&mut later_status, true),
            TermEvent::ClipboardStore(target, _) if !reads => {
                let target = clipboard(*target);
                let seen = later_stores.contains(&target);
                if !seen {
                    later_stores.push(target);
                }
                seen
            }
            _ => false,
        };
        if !moot {
            kept.push(event);
        }
    }
    kept.reverse();
    let mut rung = false;
    kept.retain(|event| !matches!(event, TermEvent::Bell) || !std::mem::replace(&mut rung, true));
    kept
}

/// Parses `bytes` into the screen with it locked: the lease first, so the view waits for the batch rather than the
/// other way round.
fn parse_locked(screen: &FairMutex<crate::screen::Own>, bytes: &[u8]) {
    let lease = screen.lease();
    let mut own = screen.lock_unfair();
    own.terminal.advance(bytes);
    drop(own);
    drop(lease);
}

#[cfg(test)]
mod tests;
