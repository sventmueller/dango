//! Joining a terminal of a paired server, whose connection then carries the terminal alone in frames (E496).

use std::io;
use std::os::unix::net::UnixStream;

use ide_wire_types::capability::FRAMES;
use ide_wire_types::{Call, Exchange, Frames};

use super::{ASK, Server, dialed, pool};

/// The history a terminal starts with, which a phone's network carries in a moment.
const HISTORY: u32 = 256 * 1024;

/// The server's number of the terminal the snapshot calls `session`; `None` for a tab nothing runs behind.
fn terminal_of(session: &str) -> Option<u64> {
    let (_, number) = session.rsplit_once(['-', ':'])?;
    number.strip_prefix('t')?.parse().ok()
}

/// Whether `server` streams its terminals in frames, which an older one does not.
fn streams(server: &Server, version: &str) -> io::Result<bool> {
    pool::with(server, version, |connection| Ok(connection.can.can(FRAMES)))
}

/// Why no stream leads to a terminal, whatever is tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoStream {
    /// This iPhone knows the server, which is too old for it.
    pub(crate) paired: bool,
}

impl NoStream {
    pub(crate) fn of(error: &io::Error) -> Option<NoStream> {
        error.get_ref()?.downcast_ref().copied()
    }
}

impl std::fmt::Display for NoStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no server streams this terminal")
    }
}

impl std::error::Error for NoStream {}

/// The largest answer to an attach, which says no more than whether it was taken.
const ANSWER: usize = 64 * 1024;

/// Joins the terminal the snapshot calls `session` on the paired server it runs on, whether that one answered the last
/// time or not; [`NoStream`] where there is none to join.
#[cfg(target_os = "ios")]
pub(crate) fn open(session: &str, version: &str, room: (u16, u16)) -> io::Result<UnixStream> {
    let none = |paired| io::Error::new(io::ErrorKind::Unsupported, NoStream { paired });
    let prefix = ide_companion::mac_prefix(session);
    let bound = super::routes().of_prefix(prefix).cloned();
    let server = match bound {
        Some(server) => server,
        None => match (super::saved()?.into_iter()).find(|server| server.prefix.as_deref() == Some(prefix)) {
            Some(server) => server,
            // Another try finds it once every server was asked for its ids.
            None if super::route::Route::of_prefix(prefix).undecided() => {
                return Err(io::ErrorKind::NotConnected.into());
            }
            None => return Err(none(false)),
        },
    };
    let terminal = terminal_of(session).ok_or_else(|| none(true))?;
    if !streams(&server, version)? {
        return Err(none(true));
    }
    attach(&server, terminal, room)
}

/// Joins terminal `terminal` of `server` as a view with room for `columns` and `rows`, which changes nothing about the
/// terminal until something is typed.
fn attach(server: &Server, terminal: u64, (columns, rows): (u16, u16)) -> io::Result<UnixStream> {
    let (stream, _) = dialed(server)?;
    join(stream, terminal, (columns, rows))
}

fn join(stream: UnixStream, terminal: u64, (columns, rows): (u16, u16)) -> io::Result<UnixStream> {
    stream.set_read_timeout(Some(ASK))?;
    let mut exchange = Exchange::over(stream, ANSWER);
    exchange.result(Call::Attach {
        id: terminal,
        columns,
        rows,
        frames: Some(Frames { history_bytes: HISTORY }),
    })?;
    let stream = exchange.into_stream();
    // A terminal nobody types in is silent for hours.
    stream.set_read_timeout(None)?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_a_session_names_is_told_from_an_agent() {
        assert_eq!(terminal_of("srv.1-t12"), Some(12));
        assert_eq!(terminal_of("srv.1-a3"), None);
        assert_eq!(terminal_of("t3"), None);
    }

    #[test]
    fn an_attach_leaves_the_frames_after_its_answer_in_the_stream() {
        use std::io::{Read as _, Write as _};
        let (app, mut server) = UnixStream::pair().unwrap();
        let answering = std::thread::spawn(move || {
            let asked = ide_wire_net::read_frame(&mut server).unwrap().unwrap();
            ide_wire_net::write_frame(&mut server, br#"{"jsonrpc":"2.0","id":1,"result":{}}"#).unwrap();
            server.write_all(b"after").unwrap();
            // macOS refuses to set a time-out on a socket whose other end is closed.
            (serde_json::from_slice::<serde_json::Value>(&asked).unwrap(), server)
        });
        let mut joined = join(app, 4, (50, 30)).unwrap();
        let mut rest = [0; 5];
        joined.read_exact(&mut rest).unwrap();
        assert_eq!(&rest, b"after");
        let (asked, _server) = answering.join().unwrap();
        assert_eq!(asked["method"], "terminal/attach");
        assert_eq!(asked["params"]["terminal"], 4);
        assert_eq!(asked["params"]["frames"]["history_bytes"], HISTORY);
    }
}
