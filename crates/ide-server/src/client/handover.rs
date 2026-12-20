//! What this build asks a server of 1.0.48 that still runs after an update (docs/phase-32.md): how it is doing, and to
//! restart or to end, each over a connection of its own. Nothing else of it is of use here; its sessions and terminals
//! stay with it until it ends.

use std::io::{BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

pub use ide_wire::handover::Ask;
use ide_wire::handover::{self, Said};
use ide_wire::{ClientKind, Status};

use super::CallError;

/// How long the server may take for each answer.
const WAIT: Duration = Duration::from_secs(5);

/// From when on a status counts as incomplete: such a server waits up to 2 seconds for its orders, names none after
/// that, and misses the work that begins while it waits.
const LATE: Duration = Duration::from_millis(500);

/// What the server at the other end of `stream` says of itself, where it is one of 1.0.48. Its welcome alone proves
/// that; one that then does not say how it is doing may have work.
pub fn status(stream: UnixStream, client: ClientKind, version: &str) -> Result<Status, CallError> {
    let mut connection = Connection::new(stream)?;
    let (instance, older) = connection.welcomed(client, version)?;
    Ok(match connection.status(2) {
        Ok(Said::Status(status)) => status,
        _ => Status {
            instance,
            version: older,
            unknown: true,
            ..Status::default()
        },
    })
}

/// Has the server at the other end of `stream` carry out `ask`; what it says of itself where work keeps it from
/// [`Ask::RestartIfIdle`], or may, or it was asked for that, `None` where it agreed.
pub fn ask(stream: UnixStream, client: ClientKind, version: &str, ask: &Ask) -> Result<Option<Status>, CallError> {
    let mut connection = Connection::new(stream)?;
    connection.welcomed(client, version)?;
    if *ask == Ask::RestartIfIdle
        && let Said::Status(status) = connection.status(2)?
        && !status.is_idle()
    {
        return Ok(Some(status));
    }
    match connection.said(3, ask)? {
        Said::Status(status) => Ok(Some(status)),
        Said::Done => Ok(None),
        Said::Refused { reason } => Err(CallError::Refused(reason.into())),
        Said::Welcome { .. } => Err(CallError::Closed),
    }
}

struct Connection {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Connection {
    fn new(stream: UnixStream) -> Result<Connection, CallError> {
        let reader = stream.try_clone().map_err(|_| CallError::Closed)?;
        (reader.set_read_timeout(Some(WAIT))).map_err(|_| CallError::Closed)?;
        Ok(Connection {
            reader: BufReader::new(reader),
            writer: stream,
        })
    }

    /// The instance and the version of the server, once it welcomed `client`.
    fn welcomed(&mut self, client: ClientKind, version: &str) -> Result<(String, String), CallError> {
        let version = version.to_owned();
        match self.said(1, &Ask::Hello { client, version })? {
            Said::Welcome { instance, version } => Ok((instance, version)),
            Said::Refused { reason } => Err(CallError::Refused(reason.into())),
            Said::Status(_) | Said::Done => Err(CallError::Closed),
        }
    }

    /// What the server says of itself, asked as call `id`.
    fn status(&mut self, id: i64) -> Result<Said, CallError> {
        let asked = Instant::now();
        let said = self.said(id, &Ask::Status)?;
        Ok(match said {
            Said::Status(status) => Said::Status(told(status, asked.elapsed())),
            said => said,
        })
    }

    /// What the server answers `ask`, sent as call `id`.
    fn said(&mut self, id: i64, ask: &Ask) -> Result<Said, CallError> {
        (self.writer.write_all(&handover::frame(id, ask))).map_err(|_| CallError::Closed)?;
        loop {
            let body = match ide_process::framing::read(&mut self.reader) {
                Ok(Some(body)) => body,
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Err(CallError::Expired);
                }
                Ok(None) | Err(_) => return Err(CallError::Closed),
            };
            match handover::read(&body) {
                Ok(Some((answered, said))) if answered == id => return Ok(said),
                Ok(_) => {}
                Err(_) => return Err(CallError::Closed),
            }
        }
    }
}

/// `status` as far as it can be believed, which took `took` to come.
fn told(status: Status, took: Duration) -> Status {
    Status {
        unknown: status.unknown || took >= LATE,
        ..status
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // The other end of a bridge waits for the end of what this side writes.
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;
    use std::sync::{Arc, Mutex};

    use ide_wire::handover::testing;

    use super::super::{Client, ConnectError};
    use super::*;

    type Heard = Arc<Mutex<Vec<Receiver<String>>>>;

    /// Opens streams to a server of 1.0.48 in which `running` runs, and what each connection's server heard.
    fn older(running: &[&str]) -> (impl Fn() -> std::io::Result<UnixStream>, Heard) {
        let running: Vec<String> = running.iter().map(|name| (*name).to_owned()).collect();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::clone(&heard);
        let open = move || {
            let (ours, theirs) = UnixStream::pair()?;
            let heard = testing::serve(theirs, running.clone())?;
            connections.lock().unwrap().push(heard);
            Ok(ours)
        };
        (open, heard)
    }

    fn calls(heard: &Mutex<Vec<Receiver<String>>>) -> Vec<Vec<String>> {
        (heard.lock().unwrap().drain(..))
            .map(|connection| connection.iter().collect())
            .collect()
    }

    #[test]
    fn a_server_of_1_0_48_is_known_at_the_second_try_and_says_what_runs_in_it() {
        let (open, heard) = older(&["claude"]);
        let Err(ConnectError::Older(status)) = Client::reach(open, ClientKind::Mac, "1.0.49") else {
            panic!("it is found to be the older one");
        };
        assert_eq!(*status, testing::status(&["claude"]));
        assert_eq!(
            calls(&heard),
            [vec![], vec!["hello".to_owned(), "status".to_owned()]],
            "it read nothing of the new hello"
        );
    }

    /// As one whose factory hangs; else the app would take it for no server and start its sessions a second time.
    #[test]
    fn one_that_does_not_say_how_it_is_doing_is_the_older_one_with_work_unknown() {
        let open = || {
            let (ours, mut theirs) = UnixStream::pair()?;
            std::thread::spawn(move || {
                let mut reader = BufReader::new(theirs.try_clone().unwrap());
                let hello = ide_process::framing::read(&mut reader).unwrap().unwrap();
                if serde_json::from_slice::<serde_json::Value>(&hello).unwrap()["type"] == "call" {
                    let welcome = r#"{"type":"reply","id":1,"reply":{"reply":"welcome","with":{"instance":"old","version":"1.0.48","protocol":4}}}"#;
                    (theirs.write_all(&ide_process::framing::frame(welcome.as_bytes()))).unwrap();
                    let _ = ide_process::framing::read(&mut reader);
                }
                let _ = theirs.shutdown(std::net::Shutdown::Both);
            });
            Ok(ours)
        };
        let Err(ConnectError::Older(status)) = Client::reach(open, ClientKind::Mac, "1.0.49") else {
            panic!("its welcome tells it");
        };
        assert_eq!((status.instance.as_str(), status.version.as_str()), ("old", "1.0.48"));
        assert!(status.unknown && !status.is_idle());
    }

    #[test]
    fn it_restarts_and_ends_when_asked_and_names_the_work_that_keeps_it() {
        let (open, heard) = older(&["claude"]);
        let told = |what: Ask| ask(open().unwrap(), ClientKind::Mac, "1.0.49", &what);
        assert_eq!(told(Ask::RestartIfIdle), Ok(Some(testing::status(&["claude"]))));
        assert_eq!(told(Ask::Restart), Ok(None));
        assert_eq!(told(Ask::Shutdown), Ok(None));
        let names: Vec<_> = calls(&heard)
            .into_iter()
            .filter_map(|calls| calls.into_iter().nth(1))
            .collect();
        assert_eq!(names, ["status", "restart", "shutdown"]);
        let (idle, heard) = older(&[]);
        let restarted = ask(idle().unwrap(), ClientKind::Mac, "1.0.49", &Ask::RestartIfIdle);
        assert_eq!(restarted, Ok(None));
        assert_eq!(calls(&heard), [["hello", "status", "restart_if_idle"]]);
    }

    #[test]
    fn a_status_that_came_late_may_lack_the_orders() {
        let idle = || testing::status(&[]);
        assert!(told(idle(), Duration::from_millis(50)).is_idle());
        assert!(!told(idle(), Duration::from_secs(1)).is_idle());
        assert!(!told(idle(), Duration::from_secs(2)).is_idle());
    }

    /// Neither a server that ends every connection, as one that starts or ends may, nor one of this build is taken for
    /// the older one.
    #[test]
    fn only_a_server_that_welcomes_the_hello_of_then_is_the_older_one() {
        let opened = std::cell::Cell::new(0);
        let ending = || {
            opened.set(opened.get() + 1);
            UnixStream::pair().map(|(ours, _)| ours)
        };
        let error = Client::reach(ending, ClientKind::Mac, "1").err().unwrap();
        assert!(matches!(error, ConnectError::Handshake(CallError::Closed)), "{error}");
        assert_eq!(opened.get(), 2);

        let hub = crate::Hub::new("9.9.9", |_| {});
        let dir = ide_core::testing::Scratch::new("handover-new");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        crate::serve(endpoint.listen().unwrap(), hub).unwrap();
        let refused = status(endpoint.connect().unwrap(), ClientKind::Mac, "1");
        assert!(matches!(refused, Err(CallError::Refused(_))), "{refused:?}");
    }
}
