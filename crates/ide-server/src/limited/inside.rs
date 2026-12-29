//! What `ide-server` does inside the hull of a limited session under Linux: it joins the port an agent expects to the
//! socket of the session's exit (docs/phase-42.md, E651), and in place of an agent it looks whether the hull holds.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Ending, Kind, Supervisor};

/// `limited-join <port> <socket> <program> [<argument> …]`.
pub const JOIN: &str = "limited-join";
/// `limited-look <project> <outside file> <outside port> <outside socket> <exit port>`, which ends with a [`Finding`].
pub const LOOK: &str = "limited-look";
/// `limited-tools <socket>`, which joins standard input and output to the socket of the session's tools.
pub const TOOLS: &str = "limited-tools";
/// The variable with the session's secret for the exit.
pub(super) const SECRET: &str = "LIMITED_SECRET";

/// What a look at the hull found, as the exit code that says it. None is one of a program that failed to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Finding {
    Holds = 10,
    ProjectUnreadable = 11,
    FilesOpen = 12,
    NetworkOpen = 13,
    ExitSilent = 14,
}

impl Finding {
    pub(super) fn of(code: i32) -> Option<Finding> {
        [
            Finding::Holds,
            Finding::ProjectUnreadable,
            Finding::FilesOpen,
            Finding::NetworkOpen,
            Finding::ExitSilent,
        ]
        .into_iter()
        .find(|finding| *finding as i32 == code)
    }
}

/// Runs the program `args` name with their port joined to their socket, and gives its exit code.
pub fn join(args: &[String]) -> io::Result<i32> {
    let [port, socket, program, rest @ ..] = args else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let port: u16 = port.parse().map_err(io::Error::other)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let socket = socket.clone();
    let thread = std::thread::Builder::new().name("join".into());
    thread.spawn(move || {
        for inside in listener.incoming().flatten() {
            // A connection that cannot be joined closes, which its caller sees.
            let _closed = joined(inside, &socket);
        }
    })?;
    let mut command = Command::new(program);
    // An agent without tools of its own reads its prompt there; it is empty for every other.
    command.args(rest).stdin(Stdio::inherit());
    let supervisor = Supervisor::global();
    let agent = supervisor.spawn_awaited(command, Kind::Tool, program.as_str())?;
    loop {
        match supervisor.wait(agent.id, Duration::from_secs(3600)) {
            None => {}
            Some(Ending::Code(code)) => return Ok(code),
            Some(Ending::Signal(signal)) => return Ok(128 + signal),
            Some(Ending::Unknown) => return Ok(1),
        }
    }
}

/// Passes what the agent says to its tools on to the socket `args` name, and back what they answer.
pub fn tools(args: &[String]) -> io::Result<()> {
    let [socket] = args else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let mut answers = UnixStream::connect(socket)?;
    let mut asks = answers.try_clone()?;
    std::thread::Builder::new().name("tools-ask".into()).spawn(move || {
        let _ended = io::copy(&mut io::stdin().lock(), &mut asks);
        let _closed = asks.shutdown(Shutdown::Write);
    })?;
    let mut out = io::stdout().lock();
    let mut buffer = [0; 16 * 1024];
    loop {
        let read = answers.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        out.write_all(buffer.get(..read).unwrap_or_default())?;
        out.flush()?;
    }
}

fn joined(inside: TcpStream, socket: &str) -> io::Result<()> {
    let outside = UnixStream::connect(socket)?;
    let (mut asks, mut asked) = (inside.try_clone()?, outside.try_clone()?);
    let thread = || std::thread::Builder::new().name("join-one".into());
    thread().spawn(move || {
        let _ended = io::copy(&mut asks, &mut asked);
        let _closed = asked.shutdown(Shutdown::Write);
    })?;
    let (mut answers, mut answered) = (outside, inside);
    thread().spawn(move || {
        let _ended = io::copy(&mut answers, &mut answered);
        let _closed = (answered.shutdown(Shutdown::Both), answers.shutdown(Shutdown::Both));
    })?;
    Ok(())
}

/// Looks at the hull from inside, and gives a [`Finding`] as the exit code.
pub fn look(args: &[String]) -> io::Result<i32> {
    let [project, file, port, socket, exit] = args else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let port: u16 = port.parse().map_err(io::Error::other)?;
    let exit: u16 = exit.parse().map_err(io::Error::other)?;
    let secret = std::env::var(SECRET).unwrap_or_default();
    let finding = if !succeeds("reading the project", std::fs::read_dir(project)) {
        Finding::ProjectUnreadable
    } else if succeeds("reading a file outside", std::fs::File::open(file)) {
        Finding::FilesOpen
    } else if succeeds("reaching a port outside", connected(port))
        || succeeds("reaching a socket outside", UnixStream::connect(socket))
    {
        Finding::NetworkOpen
    } else if !succeeds("asking the exit", answered(exit, &secret)) {
        Finding::ExitSilent
    } else {
        Finding::Holds
    };
    Ok(finding as i32)
}

fn connected(port: u16) -> io::Result<TcpStream> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&address, Duration::from_secs(1))
}

/// Whether `tried` went well, telling standard error how it went.
fn succeeds<T>(what: &str, tried: io::Result<T>) -> bool {
    match tried {
        Ok(_) => {
            eprintln!("{what}: possible");
            true
        }
        Err(error) => {
            eprintln!("{what}: {error}");
            false
        }
    }
}

/// Has the exit at `port` list its model, which it does for who knows `secret`.
fn answered(port: u16, secret: &str) -> io::Result<()> {
    let mut exit = connected(port)?;
    exit.set_read_timeout(Some(Duration::from_secs(3)))?;
    let request = format!("GET /v1/models HTTP/1.1\r\nhost: localhost\r\nx-api-key: {secret}\r\n\r\n");
    exit.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    exit.take(64 * 1024).read_to_end(&mut answer)?;
    if answer.starts_with(b"HTTP/1.1 200 ") {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// The same look for macOS, where the server's own program has no commands: its arguments are those of [`LOOK`].
pub(super) const LOOK_SCRIPT: &str = r#"/bin/ls "$1" >/dev/null 2>&1 || exit 11
/bin/cat "$2" >/dev/null 2>&1 && exit 12
/usr/bin/nc -z -w 1 127.0.0.1 "$3" >/dev/null 2>&1 && exit 13
/usr/bin/nc -w 1 -U "$4" </dev/null >/dev/null 2>&1 && exit 13
printf 'x-api-key: %s\n' "$LIMITED_SECRET" |
  /usr/bin/curl -s -f -m 3 -o /dev/null -H @- "http://127.0.0.1:$5/v1/models" || exit 14
exit 10
"#;

/// Whether `program` is the one that has the commands of this file.
pub(super) fn has_commands(program: &Path) -> bool {
    program.is_file() && program.file_name() == Some(OsStr::new("ide-server"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn free_port() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn a_port_is_joined_to_the_socket_while_the_agent_runs_and_its_end_is_passed_on() {
        let folder = ide_core::testing::scratch("join");
        let socket = folder.join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        let answering = std::thread::spawn(move || {
            let (mut line, _) = listener.accept().unwrap();
            let mut asked = [0; 5];
            line.read_exact(&mut asked).unwrap();
            line.write_all(&asked).unwrap();
            line.write_all(b" back").unwrap();
        });
        let port = free_port().to_string();
        let script = r#"test "$(printf there | /usr/bin/nc -w 5 127.0.0.1 "$1")" = "there back" && exit 7"#;
        let has_nc = Path::new("/usr/bin/nc").exists() && cfg!(target_os = "macos");
        if has_nc {
            let socket = socket.to_str().unwrap();
            let args = words(&[&port, socket, "/bin/sh", "-c", script, "sh", &port]);
            assert_eq!(join(&args).unwrap(), 7);
            answering.join().unwrap();
        }
        assert!(join(&words(&["1"])).is_err());
    }

    #[test]
    fn a_look_without_a_hull_finds_what_is_open() {
        let folder = ide_core::testing::scratch("look");
        let (file, socket) = (folder.join("file"), folder.join("s"));
        let look_at = |project: &Path, port: u16| {
            let port = port.to_string();
            let paths = [project, &file, &socket].map(|path| path.to_str().unwrap());
            let code = look(&words(&[paths[0], paths[1], &port, paths[2], "1"])).unwrap();
            Finding::of(code).unwrap()
        };
        let closed = free_port();
        assert_eq!(look_at(&folder.join("none"), closed), Finding::ProjectUnreadable);
        assert_eq!(look_at(&folder, closed), Finding::ExitSilent);
        let _listener = UnixListener::bind(&socket).unwrap();
        assert_eq!(look_at(&folder, closed), Finding::NetworkOpen);
        std::fs::write(&file, "x").unwrap();
        assert_eq!(look_at(&folder, closed), Finding::FilesOpen);
        assert_eq!([0, 1, 126, 127, 137].map(Finding::of), [None; 5]);
    }
}
