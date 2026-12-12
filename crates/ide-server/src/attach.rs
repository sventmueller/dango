//! The program a client's terminal view runs in place of the shell (docs/phase-22.md, E290): it joins its own
//! terminal to one the server holds, like `tmux attach`, so the view keeps all it does while the shell lives on in the
//! server. Its terminal is switched to raw mode, so every key reaches the server's shell unchanged.

use std::io::{self, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ide_wire::{Call, Endpoint, Message, Reply};
use rustix::termios::{self, OptionalActions, Termios};

/// How often the size of this program's terminal is compared with what the server knows.
const SIZE_CHECK: Duration = Duration::from_millis(150);

/// Joins standard input and output to terminal `id` of the server at `endpoint` until either ends; the exit code.
pub fn run(endpoint: &Endpoint, id: u64) -> i32 {
    match attach(endpoint, id) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("\r\n{error}\r");
            1
        }
    }
}

fn attach(endpoint: &Endpoint, id: u64) -> io::Result<()> {
    let (columns, rows) = size();
    let stream = endpoint.connect()?;
    let mut writer = stream.try_clone()?;
    writer.write_all(
        &Message::Call {
            id: 1,
            call: Call::Attach { id, columns, rows },
        }
        .to_frame(),
    )?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let body = ide_process::framing::read(&mut reader)?.ok_or_else(|| io::Error::other("the server hung up"))?;
    match Message::from_body(&body).map_err(io::Error::other)? {
        Message::Reply {
            reply: Reply::Attached, ..
        } => {}
        Message::Reply {
            reply: Reply::Refused { reason },
            ..
        } => return Err(io::Error::other(reason)),
        _ => return Err(io::Error::other("unexpected answer")),
    }
    let _raw = Raw::enter();
    follow_size(endpoint.clone(), id, (columns, rows));
    let upward = std::thread::Builder::new().name("attach-up".into()).spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut writer);
        let _ = writer.shutdown(std::net::Shutdown::Write);
    })?;
    copy_down(reader, &stream);
    drop(upward);
    Ok(())
}

fn copy_down(mut reader: BufReader<UnixStream>, stream: &UnixStream) {
    let mut buffer = [0u8; 64 * 1024];
    let mut stdout = io::stdout().lock();
    loop {
        match reader.read(&mut buffer) {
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

/// Tells the server whenever this program's terminal changes its size, on a thread of its own.
fn follow_size(endpoint: Endpoint, id: u64, mut known: (u16, u16)) {
    let spawned = std::thread::Builder::new().name("attach-size".into()).spawn(move || {
        loop {
            std::thread::sleep(SIZE_CHECK);
            let now = size();
            if now == known || now == (0, 0) {
                continue;
            }
            known = now;
            let Ok(client) = crate::Client::connect(&endpoint, ide_wire::ClientKind::Cli, ide_product::VERSION) else {
                return;
            };
            let (columns, rows) = now;
            let _ = client.call(Call::Resize { id, columns, rows }, Duration::from_secs(2));
        }
    });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot start the size watch: {error}"));
    }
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
