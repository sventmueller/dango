//! One session on a connection, for a terminal or a stand-in. A server takes only so many sessions on one connection
//! (`MaxSessions`, ten by default), and ssh answers a refusal by silently opening a connection of its own, signed in
//! anew; here that is off, and the app opens a further master instead (`Connection`), which a refused session asks for
//! with a file beside the control socket and waits for.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::{Forward, SSH};

/// The most masters of one workspace.
pub(crate) const MASTERS: usize = 4;
/// How long a refused session waits before it looks for room again.
const RETRY: Duration = Duration::from_millis(500);
/// How long a program without a terminal waits for room, which includes the user's signing in.
const PATIENCE: Duration = Duration::from_secs(120);
/// What ssh says when the server takes no further session on a connection.
const REFUSED: &str = "Session open refused by peer";
/// The exit status of ssh's own errors.
const SSH_ERROR: i32 = 255;

/// The options that keep a client on the master at `control`: it neither becomes a master nor opens a connection of
/// its own, and says why it was refused whatever `LogLevel` the user's configuration sets.
pub(crate) fn shared(control: &Path) -> Vec<String> {
    vec![
        "-S".into(),
        control.to_string_lossy().into_owned(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        "ProxyCommand=/usr/bin/false".into(),
        "-o".into(),
        "LogLevel=ERROR".into(),
    ]
}

/// The control socket of the workspace's master `n`, counted from 0, whose first one has `control`.
pub(crate) fn socket(control: &Path, n: usize) -> PathBuf {
    if n == 0 {
        control.to_path_buf()
    } else {
        beside(control, &format!("-{}", n + 1))
    }
}

/// The file whose presence asks for a further master; it holds how many refused the session.
pub(crate) fn wanted(control: &Path) -> PathBuf {
    beside(control, ".more")
}

/// The file whose presence says that no further master opens, as the last one did not.
pub(crate) fn full(control: &Path) -> PathBuf {
    beside(control, ".full")
}

fn beside(control: &Path, suffix: &str) -> PathBuf {
    let mut name = control.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    control.with_file_name(name)
}

/// Runs `command` there with this process's pipes, or with its terminal where `terminal`, waiting for room on the
/// connection; the exit status of what ran there, or ssh's own.
pub(crate) fn run(forward: &Forward, terminal: bool, command: &str) -> i32 {
    let started = Instant::now();
    let mut told = false;
    loop {
        let mut tried = 0;
        for n in 0..MASTERS {
            let control = socket(&forward.control, n);
            if !control.exists() {
                continue;
            }
            tried += 1;
            match attempt(client(forward, &control, terminal, command)) {
                Ok(Attempt::Refused) => {}
                Ok(Attempt::Ended(status)) => return status,
                Err(error) => {
                    eprintln!("stand-in: ssh: {error}");
                    return 127;
                }
            }
        }
        if !forward.control.exists() {
            eprintln!("stand-in: the connection is closed");
            return SSH_ERROR;
        }
        let closed = full(&forward.control).exists();
        if !terminal && (closed || started.elapsed() > PATIENCE) {
            eprintln!("stand-in: the server takes no further session on this connection");
            return SSH_ERROR;
        }
        if !closed
            && let Err(error) = std::fs::write(wanted(&forward.control), tried.to_string())
            && !told
        {
            told = true;
            eprintln!("stand-in: cannot ask for a further connection: {error}");
        }
        std::thread::sleep(RETRY);
    }
}

fn client(forward: &Forward, control: &Path, terminal: bool, command: &str) -> Command {
    let mut ssh = Command::new(SSH);
    ssh.args(&forward.options)
        .args([if terminal { "-t" } else { "-T" }, "-o", "BatchMode=yes"])
        .args(shared(control))
        .args(forward.target.port_args())
        .args(["--", &forward.target.destination(), command]);
    ssh
}

#[derive(Debug, PartialEq)]
enum Attempt {
    Refused,
    Ended(i32),
}

/// Runs `ssh` with this process's input and output and passes its messages on, but for those of a refusal.
fn attempt(mut ssh: Command) -> std::io::Result<Attempt> {
    let mut child = ssh.stderr(Stdio::piped()).spawn()?;
    let refused = pass_on(&mut child);
    let status = code(child.wait()?);
    Ok(if refused && status == SSH_ERROR {
        Attempt::Refused
    } else {
        Attempt::Ended(status)
    })
}

fn pass_on(child: &mut Child) -> bool {
    let Some(messages) = child.stderr.take() else {
        return false;
    };
    let mut refused = false;
    let mut line = Vec::new();
    let mut messages = BufReader::new(messages);
    while messages.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line);
        if text.contains(REFUSED) {
            refused = true;
        } else if !(refused && text.starts_with("Connection closed by UNKNOWN")) {
            let _ = std::io::stderr().write_all(&line);
        }
        line.clear();
    }
    refused
}

fn code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(message: &str, status: i32) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &format!("echo '{message}' >&2; exit {status}")]);
        command
    }

    #[test]
    fn only_a_refusal_by_the_server_is_tried_again() {
        let refusal = "mux_client_request_session: session request failed: Session open refused by peer";
        assert_eq!(attempt(says(refusal, 255)).unwrap(), Attempt::Refused);
        assert_eq!(attempt(says("Permission denied", 255)).unwrap(), Attempt::Ended(255));
        assert_eq!(attempt(says(refusal, 3)).unwrap(), Attempt::Ended(3));
        assert_eq!(attempt(says("", 0)).unwrap(), Attempt::Ended(0));
        let mut killed = Command::new("/bin/sh");
        killed.args(["-c", "kill -9 $$"]);
        assert_eq!(attempt(killed).unwrap(), Attempt::Ended(137));
    }

    #[test]
    fn a_session_without_a_connection_fails_at_once() {
        let dir = ide_core::testing::scratch("remote-session");
        let forward = Forward {
            target: crate::Target::default(),
            control: dir.join("c"),
            options: Vec::new(),
            base: None,
        };
        assert_eq!(run(&forward, true, "true"), SSH_ERROR);
        assert!(!wanted(&forward.control).exists());
    }

    #[test]
    fn the_masters_sockets_and_marks_lie_beside_the_first() {
        let control = Path::new("/tmp/r/c-7-0");
        assert_eq!(socket(control, 0), control);
        assert_eq!(socket(control, 2), Path::new("/tmp/r/c-7-0-3"));
        assert_eq!(wanted(control), Path::new("/tmp/r/c-7-0.more"));
        assert_eq!(full(control), Path::new("/tmp/r/c-7-0.full"));
    }
}
