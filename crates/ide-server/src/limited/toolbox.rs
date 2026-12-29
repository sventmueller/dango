//! The tools a limited session's agent has from the server, which it reaches over a socket of its session; only a process
//! of that session is heard there (docs/phase-42.md, E654).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_core::diag;
use ide_mcp::link::Outcome;
use ide_mcp::protocol::{Heard, hear};
use ide_process::Supervisor;
use serde_json::Value;

/// The longest line the agent may say, in bytes.
const LINE: u64 = 1024 * 1024;
const CONNECTIONS: usize = 8;

/// What the server does for the agent of one kind of session.
pub(crate) trait Toolbox: Send + Sync {
    fn names(&self) -> Vec<&'static str>;

    /// What the agent is told of them at first.
    fn known(&self) -> &str;

    /// The tools as the Model Context Protocol lists them.
    fn listed(&self) -> Vec<Value>;

    fn call(&self, name: &str, arguments: &Value) -> Outcome;
}

/// The socket at which a session's agent finds its tools, open until it is dropped.
pub(crate) struct ToolDoor {
    socket: PathBuf,
    closed: Arc<AtomicBool>,
}

impl Drop for ToolDoor {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        // The listener looks at `closed` once somebody comes.
        drop(UnixStream::connect(&self.socket));
    }
}

/// Opens `tools` at `socket` for the processes the supervisor knows as those of `owner`.
pub(crate) fn open(socket: &Path, owner: String, tools: Arc<dyn Toolbox>) -> io::Result<ToolDoor> {
    open_for(socket, tools, move |line| is_of(line, &owner))
}

/// Whether the program at the other end of `line` runs in the session `owner`. Its number is that of a process the
/// supervisor started, not something it says of itself.
fn is_of(line: &UnixStream, owner: &str) -> bool {
    let pid = ide_wire::peer_pid(line)
        .inspect_err(|error| diag::report("telling who asks for a session's tools", error))
        .ok();
    let held = pid.and_then(|pid| Supervisor::global().agent_above(pid));
    held.is_some_and(|held| held.owner.as_deref() == Some(owner))
}

pub(crate) fn open_for(
    socket: &Path,
    tools: Arc<dyn Toolbox>,
    is_known: impl Fn(&UnixStream) -> bool + Send + 'static,
) -> io::Result<ToolDoor> {
    let listener = UnixListener::bind(socket)?;
    let closed = Arc::new(AtomicBool::new(false));
    let ends = Arc::clone(&closed);
    let served = Arc::new(());
    let thread = || std::thread::Builder::new().name("session-tools".into());
    thread().spawn(move || {
        while !ends.load(Ordering::SeqCst) {
            let line = match listener.accept() {
                Ok((line, _)) => line,
                Err(error) => {
                    diag::report("a connection to a session's tools", error);
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
            };
            if Arc::strong_count(&served) > CONNECTIONS || !is_known(&line) {
                continue;
            }
            let (tools, place) = (Arc::clone(&tools), Arc::clone(&served));
            let begun = thread().spawn(move || {
                let _place = place;
                // An agent that went away needs to be told nothing.
                let _gone = serve(&*tools, &line);
            });
            if let Err(error) = begun {
                diag::report("serving a session's tools", error);
            }
        }
    })?;
    Ok(ToolDoor {
        socket: socket.to_path_buf(),
        closed,
    })
}

fn serve(tools: &dyn Toolbox, line: &UnixStream) -> io::Result<()> {
    let mut from = BufReader::new(line);
    let mut said = Vec::new();
    loop {
        said.clear();
        let read = from.by_ref().take(LINE).read_until(b'\n', &mut said)?;
        if read == 0 || !said.ends_with(b"\n") {
            return Ok(());
        }
        let reply = match hear(&String::from_utf8_lossy(&said)) {
            Heard::Reply(reply) => reply,
            Heard::Greeting { request, params } => request.greeted(&params, Some(tools.known())),
            Heard::List(request) => request.listed(tools.listed()),
            Heard::Call {
                request,
                name,
                arguments,
            } => request.called(tools.call(&name, &arguments)),
            Heard::Cancel(_) | Heard::Nothing => continue,
        };
        let mut text = reply.to_string();
        text.push('\n');
        (&mut &*line).write_all(text.as_bytes())?;
    }
}

/// What the one behind `socket` answers `line`; nothing where it hears nobody.
#[cfg(test)]
pub(crate) fn asked(socket: &Path, line: &Value) -> Option<Value> {
    let mut to = UnixStream::connect(socket).expect("connects");
    to.set_read_timeout(Some(Duration::from_secs(20))).expect("a socket");
    to.write_all(format!("{line}\n").as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(to).read_line(&mut answer).ok()?;
    serde_json::from_str(&answer).ok()
}
