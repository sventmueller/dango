//! The program a client's terminal view runs in place of the shell (docs/phase-22.md, E290): it joins its own
//! terminal to one the server holds, like `tmux attach`, so the view keeps all it does while the shell lives on in the
//! server. Its terminal is switched to raw mode, so every key reaches the server's shell unchanged.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_wire::{Call, Endpoint, Exchange};
use rustix::termios::{self, OptionalActions, Termios};

/// How often the size of this program's terminal is compared with what the server knows.
const SIZE_CHECK: Duration = Duration::from_millis(150);

/// Joins standard input and output to terminal `id` of the server at `endpoint` until either ends; the exit code.
pub fn run(endpoint: &Endpoint, id: u64) -> i32 {
    Front::default().join(endpoint, id)
}

/// This program's terminal as it is joined to one server terminal after another: what is typed between two of them
/// goes to the next, whole and unchanged, as raw mode lasts from the first one until this is dropped.
#[derive(Default)]
pub struct Front(Option<(Arc<Line>, Raw)>);

impl Front {
    /// Joins standard input and output to terminal `id` of the server at `endpoint` until either ends; the exit code.
    pub fn join(&mut self, endpoint: &Endpoint, id: u64) -> i32 {
        match self.attach(endpoint, id) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("\r\n{error}\r");
                1
            }
        }
    }

    fn attach(&mut self, endpoint: &Endpoint, id: u64) -> io::Result<()> {
        let (stream, size) = attached(endpoint, id)?;
        let line = match &self.0 {
            Some((line, _)) => Arc::clone(line),
            None => {
                let raw = Raw::enter();
                let line = Arc::new(Line::default());
                let typed = Arc::clone(&line);
                // One reader for all the terminals: a second one would take the keys of the first.
                std::thread::Builder::new()
                    .name("attach-up".into())
                    .spawn(move || typed.carry(io::stdin().lock()))?;
                self.0 = Some((Arc::clone(&line), raw));
                line
            }
        };
        let stream = Arc::new(stream);
        follow_size(endpoint.clone(), id, size, Arc::downgrade(&stream));
        line.join(&stream);
        copy_down(&stream);
        line.leave(&stream);
        Ok(())
    }
}

/// The connection to terminal `id` of the server at `endpoint`, and the size it was told.
fn attached(endpoint: &Endpoint, id: u64) -> io::Result<(UnixStream, (u16, u16))> {
    let (columns, rows) = size();
    let mut exchange = Exchange::over(endpoint.connect()?, ide_process::framing::MAX_MESSAGE);
    exchange.result(Call::Attach {
        id,
        columns,
        rows,
        frames: None,
    })?;
    Ok((exchange.into_stream(), (columns, rows)))
}

/// What is typed, on its way to the terminal joined now.
#[derive(Default)]
struct Line {
    joined: Mutex<Joined>,
    changed: Condvar,
}

#[derive(Default)]
struct Joined {
    stream: Option<Arc<UnixStream>>,
    /// Nothing more is typed.
    ended: bool,
}

impl Line {
    fn joined(&self) -> MutexGuard<'_, Joined> {
        self.joined.lock_ignoring_poison()
    }

    fn join(&self, stream: &Arc<UnixStream>) {
        let mut joined = self.joined();
        if joined.ended {
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
        joined.stream = Some(Arc::clone(stream));
        self.changed.notify_all();
    }

    fn leave(&self, stream: &Arc<UnixStream>) {
        let mut joined = self.joined();
        joined.stream.take_if(|current| Arc::ptr_eq(current, stream));
        self.changed.notify_all();
    }

    /// Hands what `typed` gives to the terminal joined at the time, until it ends.
    fn carry(&self, mut typed: impl Read) {
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            match typed.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => self.send(buffer.get(..read).unwrap_or_default()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let mut joined = self.joined();
        joined.ended = true;
        if let Some(stream) = &joined.stream {
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    }

    /// Writes `bytes` to the terminal joined now; where that one is gone or goes meanwhile, whole to the next.
    fn send(&self, bytes: &[u8]) {
        loop {
            let stream = self.current();
            if (&*stream).write_all(bytes).is_ok() {
                return;
            }
            self.leave(&stream);
        }
    }

    /// The terminal joined now, once there is one.
    fn current(&self) -> Arc<UnixStream> {
        let mut joined = self.joined();
        loop {
            if let Some(stream) = &joined.stream {
                return Arc::clone(stream);
            }
            joined = self.changed.wait(joined).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn copy_down(mut stream: &UnixStream) {
    let mut buffer = [0u8; 64 * 1024];
    let mut stdout = io::stdout().lock();
    loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let Some(bytes) = buffer.get(..read) else { break };
                if stdout.write_all(bytes).and_then(|()| stdout.flush()).is_err() {
                    break;
                }
            }
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// Tells the server whenever this program's terminal changes its size, on a thread of its own, while `joined` is.
fn follow_size(endpoint: Endpoint, id: u64, known: (u16, u16), joined: Weak<UnixStream>) {
    let is_joined = move || {
        std::thread::sleep(SIZE_CHECK);
        joined.strong_count() > 0
    };
    let spawned = (std::thread::Builder::new().name("attach-size".into()))
        .spawn(move || tell_sizes(known, is_joined, size, |now| resized(&endpoint, id, now)));
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot start the size watch: {error}"));
    }
}

/// Hands `tell` each size `size` gives that the server does not know yet, `known` at first, while `is_joined`; one that
/// did not reach the server is told again.
fn tell_sizes(
    mut known: (u16, u16),
    mut is_joined: impl FnMut() -> bool,
    mut size: impl FnMut() -> (u16, u16),
    mut tell: impl FnMut((u16, u16)) -> bool,
) {
    while is_joined() {
        let now = size();
        if now != known && now != (0, 0) && tell(now) {
            known = now;
        }
    }
}

/// Tells the server that terminal `id` is `columns` by `rows` large; whether it answered, also with a refusal.
fn resized(endpoint: &Endpoint, id: u64, (columns, rows): (u16, u16)) -> bool {
    crate::Client::connect(endpoint, ide_wire::ClientKind::Cli, ide_product::VERSION).is_ok_and(|client| {
        let told = client.call(Call::Resize { id, columns, rows }, Duration::from_secs(2));
        matches!(told, Ok(_) | Err(crate::CallError::Refused(_)))
    })
}

/// This program's terminal size in columns and rows, `(0, 0)` without a terminal.
pub fn terminal_size() -> (u16, u16) {
    size()
}

fn size() -> (u16, u16) {
    termios::tcgetwinsize(io::stdin()).map_or((0, 0), |size| (size.ws_col, size.ws_row))
}

/// Raw mode on standard input for as long as it lives.
struct Raw(Option<Termios>);

impl Raw {
    fn enter() -> Raw {
        let Ok(before) = termios::tcgetattr(io::stdin()) else {
            return Raw(None);
        };
        let mut raw = before.clone();
        raw.make_raw();
        if termios::tcsetattr(io::stdin(), OptionalActions::Now, &raw).is_err() {
            return Raw(None);
        }
        Raw(Some(before))
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        if let Some(before) = &self.0 {
            let _ = termios::tcsetattr(io::stdin(), OptionalActions::Now, before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    /// The two ends of a connection to a terminal, this program's first.
    fn connection() -> (Arc<UnixStream>, UnixStream) {
        let (here, there) = UnixStream::pair().unwrap();
        there.set_read_timeout(Some(WAIT)).unwrap();
        (Arc::new(here), there)
    }

    fn heard(mut stream: &UnixStream, length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn what_is_typed_while_no_terminal_is_joined_goes_whole_to_the_next() {
        let line = Arc::new(Line::default());
        let (typed, mut keys) = UnixStream::pair().unwrap();
        let carrying = Arc::clone(&line);
        let carried = std::thread::spawn(move || carrying.carry(typed));

        let (first, server) = connection();
        line.join(&first);
        keys.write_all(b"ls\r").unwrap();
        assert_eq!(heard(&server, 3), b"ls\r");

        drop(server);
        copy_down(&first);
        line.leave(&first);
        keys.write_all(b"make test\r").unwrap();
        let (second, server) = connection();
        line.join(&second);
        assert_eq!(heard(&server, 10), b"make test\r");

        keys.shutdown(std::net::Shutdown::Both).unwrap();
        carried.join().unwrap();
        assert_eq!(
            (&server).read(&mut [0; 1]).unwrap(),
            0,
            "the end of the input ends it too"
        );
    }

    #[test]
    fn what_a_dead_connection_does_not_take_goes_to_the_next() {
        let line = Arc::new(Line::default());
        let (dead, server) = connection();
        drop(server);
        line.join(&dead);
        let sending = Arc::clone(&line);
        let sent = std::thread::spawn(move || sending.send(b"make test\r"));
        drop(line.changed.wait_while(line.joined(), |joined| joined.stream.is_some()));
        let (next, server) = connection();
        line.join(&next);
        assert_eq!(heard(&server, 10), b"make test\r");
        sent.join().unwrap();
    }

    #[test]
    fn a_size_the_server_did_not_take_is_told_again_and_later_ones_too() {
        let sizes = [(80, 24), (100, 30), (100, 30), (100, 30), (0, 0), (120, 40)];
        let (mut left, mut now) = (sizes.len(), sizes.into_iter());
        let is_joined = || {
            let joined = left > 0;
            left = left.saturating_sub(1);
            joined
        };
        let mut told = Vec::new();
        tell_sizes(
            (80, 24),
            is_joined,
            || now.next().unwrap(),
            |size| {
                told.push(size);
                told.len() > 1
            },
        );
        assert_eq!(told, [(100, 30), (100, 30), (120, 40)]);
    }

    #[test]
    fn a_terminal_joined_after_the_input_ended_hears_that_at_once() {
        let line = Line::default();
        line.carry(io::empty());
        let (stream, server) = connection();
        line.join(&stream);
        assert_eq!((&server).read(&mut [0; 1]).unwrap(), 0);
    }
}
