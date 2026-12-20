//! A relay between the client and the server that makes one side older than it is: it takes an optional name out of the
//! handshake or gives a method a name the server does not know, and notes every message that then crosses although it
//! needs what is missing. Or it makes one side newer ([`newer`]). It also notes what the client asks for.

use std::collections::BTreeSet;
use std::io::{BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ide_process::framing;
use ide_wire::{Endpoint, capability, refusal};
use serde_json::Value;

use crate::{Done, doing, newer};

/// What is missing on which side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lacks {
    Nothing,
    /// The client does not name this.
    Client(String),
    /// The server does not offer this, so it does not send what needs it either.
    Server(String),
    /// The server does not know this method.
    Method(String),
    /// Nothing, but the side that sends this way says more than the other knows.
    Newer(Way),
}

/// What makes a method's name one that no server knows.
pub(crate) const LATER: &str = "_of_a_later_protocol";

/// What the relay saw.
#[derive(Default)]
pub(crate) struct Seen {
    /// The methods the client called.
    pub(crate) asked: BTreeSet<String>,
    /// What crossed although it needs what is missing.
    pub(crate) crossed: Vec<String>,
    /// The calls the server refused as unknown.
    pub(crate) refused: usize,
}

/// Where the relay keeps what it saw.
#[derive(Clone, Default)]
pub(crate) struct Notes(Arc<Mutex<Seen>>);

impl Notes {
    pub(crate) fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One connection through the relay.
struct Joined {
    lacks: Lacks,
    notes: Notes,
    client: Mutex<UnixStream>,
    server: Mutex<UnixStream>,
    /// The connection is a terminal's byte stream once its first call is answered.
    attached: AtomicBool,
    /// The calls that went on under a name the server does not know.
    strange: Mutex<BTreeSet<i64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    ToServer,
    ToClient,
}

/// Relays from a socket in `dir` to the server at `server`; the endpoint to connect to and what the relay sees.
pub(crate) fn start(server: &Endpoint, dir: &Path, lacks: &Lacks) -> Done<(Endpoint, Notes)> {
    let here = Endpoint::new(&dir.join("r"), &dir.join("q"));
    let listening = here.listen().map_err(doing("the relay"))?;
    let notes = Notes::default();
    let (server, lacks, noted) = (server.clone(), lacks.clone(), notes.clone());
    std::thread::spawn(move || {
        while let Ok((client, _)) = listening.listener.accept() {
            // Without a server the client's stream is dropped, which looks to it like a server that ends.
            if let Ok(server) = server.connect() {
                let _ = join(client, server, &lacks, &noted);
            }
        }
    });
    Ok((here, notes))
}

/// Carries what `client` and `server` say to each other on threads of their own until either ends.
fn join(client: UnixStream, server: UnixStream, lacks: &Lacks, notes: &Notes) -> std::io::Result<()> {
    let ends = [
        (client.try_clone()?, Way::ToServer),
        (server.try_clone()?, Way::ToClient),
    ];
    let joined = Arc::new(Joined {
        lacks: lacks.clone(),
        notes: notes.clone(),
        client: Mutex::new(client),
        server: Mutex::new(server),
        attached: AtomicBool::new(false),
        strange: Mutex::default(),
    });
    for (from, way) in ends {
        let joined = Arc::clone(&joined);
        std::thread::spawn(move || {
            let _ = joined.carry(&from, way);
            joined.close();
        });
    }
    Ok(())
}

impl Joined {
    fn write(&self, way: Way, bytes: &[u8]) -> std::io::Result<()> {
        let to = match way {
            Way::ToServer => &self.server,
            Way::ToClient => &self.client,
        };
        to.lock().unwrap_or_else(PoisonError::into_inner).write_all(bytes)
    }

    fn close(&self) {
        for stream in [&self.client, &self.server] {
            let _ = stream
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .shutdown(Shutdown::Both);
        }
    }

    fn carry(&self, from: &UnixStream, way: Way) -> std::io::Result<()> {
        let mut reader = BufReader::new(from);
        let mut first = true;
        while let Some(head) = framing::read_head(&mut reader)? {
            let mut body = Vec::new();
            framing::read_body(&mut reader, head.length, &mut body)?;
            if let Some(part) = head.part {
                if !self.takes_pieces(way) {
                    self.notes.seen().crossed.push(format!("a piece of message {part}"));
                }
                self.write(way, &framing::part(&part, &body))?;
                continue;
            }
            let mut message: Value = serde_json::from_slice(&body)?;
            if first && self.shorten(&mut message, way) {
                body = serde_json::to_vec(&message)?;
            }
            if self.estrange(&mut message, way) {
                body = serde_json::to_vec(&message)?;
            }
            let grows = self.lacks == Lacks::Newer(way);
            let welcomes = first && way == Way::ToClient && message["result"]["capabilities"].is_array();
            if grows {
                newer::grow(&mut message);
                body = serde_json::to_vec(&message)?;
            }
            let attaches = first && way == Way::ToServer && message["method"] == "terminal/attach";
            if attaches {
                self.attached.store(true, Ordering::SeqCst);
            }
            first = false;
            self.note(&message, way);
            self.write(way, &framing::frame(&body))?;
            if grows && welcomes {
                for news in newer::news() {
                    self.write(way, &framing::frame(news.to_string().as_bytes()))?;
                }
            }
            if attaches || way == Way::ToClient && self.attached.load(Ordering::SeqCst) {
                break;
            }
        }
        self.copy(reader, way)
    }

    /// Carries a terminal's bytes.
    fn copy(&self, mut reader: BufReader<&UnixStream>, way: Way) -> std::io::Result<()> {
        use std::io::Read as _;
        let mut buffer = [0u8; 4096];
        loop {
            let read = reader.read(&mut buffer)?;
            match buffer.get(..read) {
                Some(bytes) if !bytes.is_empty() => self.write(way, bytes)?,
                _ => return Ok(()),
            }
        }
    }

    fn lacks_name(&self, name: &str) -> bool {
        matches!(&self.lacks, Lacks::Client(lacked) | Lacks::Server(lacked) if lacked == name)
    }

    /// Whether the side a message goes to is one that reads pieces.
    fn takes_pieces(&self, way: Way) -> bool {
        match &self.lacks {
            Lacks::Server(name) => name != capability::PIECES,
            Lacks::Client(name) => name != capability::PIECES || way == Way::ToServer,
            Lacks::Nothing | Lacks::Method(_) | Lacks::Newer(_) => false,
        }
    }

    /// Takes what is missing out of the names in the first message `message`; whether it changed.
    fn shorten(&self, message: &mut Value, way: Way) -> bool {
        let missing = match (&self.lacks, way) {
            (Lacks::Client(name), Way::ToServer) | (Lacks::Server(name), _) => name.as_str(),
            // A call in pieces could not be told apart from others.
            (Lacks::Method(_) | Lacks::Nothing | Lacks::Newer(_), _) => capability::PIECES,
            (Lacks::Client(_), Way::ToClient) => return false,
        };
        let side = match way {
            Way::ToServer => "params",
            Way::ToClient => "result",
        };
        let Some(names) = message[side]["capabilities"].as_array_mut() else {
            return false;
        };
        let before = names.len();
        names.retain(|name| name != missing);
        names.len() != before
    }

    /// Gives a call of the method the server is not to know a name it does not know, and the server's refusal of it the
    /// name the client called; whether `message` changed.
    fn estrange(&self, message: &mut Value, way: Way) -> bool {
        let (Lacks::Method(missing), Some(id)) = (&self.lacks, message["id"].as_i64()) else {
            return false;
        };
        let strange = format!("{missing}{LATER}");
        let mut waiting = self.strange.lock().unwrap_or_else(PoisonError::into_inner);
        match way {
            Way::ToServer if message["method"] == missing.as_str() => {
                self.notes.seen().asked.insert(missing.clone());
                message["method"] = strange.into();
                waiting.insert(id);
                true
            }
            Way::ToClient if message.get("method").is_none() && waiting.remove(&id) => {
                let mut seen = self.notes.seen();
                if message["error"]["data"]["code"] == refusal::UNKNOWN {
                    seen.refused += 1;
                } else {
                    seen.crossed.push(format!("{message} as the answer to `{strange}`"));
                }
                let words = message["error"]["message"].as_str().unwrap_or_default();
                message["error"]["message"] = words.replace(&strange, missing).into();
                true
            }
            _ => false,
        }
    }

    /// Notes what `message` asks for.
    fn note(&self, message: &Value, way: Way) {
        let Some(method) = message["method"].as_str() else {
            return;
        };
        let method = method.to_owned();
        let subject = method.split('/').next().unwrap_or_default();
        let needs_missing = match (&self.lacks, way) {
            (Lacks::Server(name), _) | (Lacks::Client(name), Way::ToClient) => subject == name,
            _ => false,
        };
        let unheard = way == Way::ToClient && self.lacks_name(capability::EVENTS);
        if needs_missing || unheard {
            self.notes.seen().crossed.push(method.clone());
        }
        if way == Way::ToServer && !method.ends_with(LATER) {
            self.notes.seen().asked.insert(method);
        }
    }
}
