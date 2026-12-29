//! A server that speaks the protocol of PostgreSQL by a script, on the loopback.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::num::NonZeroU32;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use postgres_protocol::authentication::md5_hash;
use ring::{digest, hmac, pbkdf2};
use rustls::{ClientConfig, ServerConfig, ServerConnection, StreamOwned};

use crate::mail::Dial;
use crate::mail::stub::{HOST, certified};
use crate::wire::Postgres;

pub(crate) const USER: &str = "ann";
pub(crate) const PASSWORD: &str = "open sesame";

/// How the server has the user signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Open,
    Cleartext,
    Md5,
    Scram,
    /// It takes any password and does not prove that it knows it.
    Impostor,
    /// It lets nobody in, with this code, and repeats what it was told.
    Shut(&'static str),
}

/// What the server answers to a statement.
#[derive(Clone, Debug)]
pub(crate) enum Reply {
    Rows(&'static [&'static str], Vec<Vec<Option<String>>>),
    /// It carried out something that brings no rows.
    Done(&'static str),
    /// The same, after which no transaction is open.
    Ends(&'static str),
    Wrong(&'static str, &'static str),
    /// It is gone once it was told to carry the statement out.
    Gone,
    /// It announces a message of this many bytes.
    Huge(u32),
    /// It waits for data.
    Copies,
}

#[derive(Default)]
struct Said {
    lines: Mutex<Vec<String>>,
    grew: Condvar,
}

pub(crate) struct Stub {
    pub(crate) server: Postgres,
    said: Arc<Said>,
    trusted: Arc<ClientConfig>,
}

struct Scene {
    said: Arc<Said>,
    /// None where it offers no encryption.
    config: Option<Arc<ServerConfig>>,
    entry: Entry,
    /// What it answers to statements that begin so; without one a single row.
    script: Vec<(&'static str, Reply)>,
}

trait Stream: Read + Write {}
impl<S: Read + Write> Stream for S {}

impl Stub {
    pub(crate) fn new(entry: Entry, script: &[(&'static str, Reply)]) -> Stub {
        Stub::with(entry, script, true)
    }

    pub(crate) fn with(entry: Entry, script: &[(&'static str, Reply)], encrypts: bool) -> Stub {
        let (config, trusted) = certified();
        let said = Arc::new(Said::default());
        let scene = Arc::new(Scene {
            said: said.clone(),
            config: encrypts.then_some(config),
            entry,
            script: script.to_vec(),
        });
        let listener = TcpListener::bind((HOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let scene = scene.clone();
                std::thread::spawn(move || meet(&scene, socket));
            }
        });
        Stub {
            server: Postgres {
                host: HOST.into(),
                port,
                user: USER.into(),
                database: "shop".into(),
            },
            said,
            trusted,
        }
    }

    pub(crate) fn dial(&self) -> Dial {
        self.dialing()(Duration::from_secs(5))
    }

    pub(crate) fn dialing(&self) -> impl Fn(Duration) -> Dial + Send + Sync + use<> {
        let trusted = self.trusted.clone();
        move |silence| Dial::with(trusted.clone(), silence)
    }

    /// Everything the server was told, message by message.
    pub(crate) fn said(&self) -> Vec<String> {
        self.said.lines.lock().unwrap().clone()
    }

    /// The same once the server read that the client takes its leave, which the client does not wait for.
    pub(crate) fn said_to_the_end(&self) -> Vec<String> {
        let goes_on = |lines: &mut Vec<String>| lines.last().is_none_or(|last| last != "terminate");
        let lines = self.said.lines.lock().unwrap();
        let (lines, _) = (self.said.grew)
            .wait_timeout_while(lines, Duration::from_secs(10), goes_on)
            .unwrap();
        lines.clone()
    }
}

fn meet(scene: &Scene, mut socket: TcpStream) -> Option<()> {
    socket.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut first = startup(&mut socket)?;
    let mut stream: Box<dyn Stream> = Box::new(socket.try_clone().ok()?);
    if first.starts_with(&80_877_103_i32.to_be_bytes()) {
        let Some(config) = &scene.config else {
            return socket.write_all(b"N").ok();
        };
        socket.write_all(b"S").ok()?;
        let tls = ServerConnection::new(config.clone()).ok()?;
        stream = Box::new(StreamOwned::new(tls, socket.try_clone().ok()?));
        first = startup(&mut stream)?;
    }
    let told = String::from_utf8_lossy(first.get(4..)?).replace('\0', " ");
    note(scene, format!("startup {}", told.trim_end()));
    if let_in(scene, &mut stream).is_some() {
        serve(scene, &mut stream);
    }
    // The clones would keep the connection open.
    socket.shutdown(std::net::Shutdown::Both).ok()
}

fn note(scene: &Scene, what: String) {
    scene.said.lines.lock().unwrap().push(what);
    scene.said.grew.notify_all();
}

fn startup(stream: &mut impl Read) -> Option<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let mut body = vec![0; usize::try_from(u32::from_be_bytes(length)).ok()?.checked_sub(4)?];
    stream.read_exact(&mut body).ok()?;
    Some(body)
}

fn hear(stream: &mut dyn Stream) -> Option<(u8, Vec<u8>)> {
    let mut tag = [0];
    stream.read_exact(&mut tag).ok()?;
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let mut body = vec![0; usize::try_from(u32::from_be_bytes(length)).ok()?.checked_sub(4)?];
    stream.read_exact(&mut body).ok()?;
    Some((tag[0], body))
}

fn say(stream: &mut dyn Stream, tag: u8, body: &[u8]) -> Option<()> {
    let length = u32::try_from(body.len() + 4).ok()?.to_be_bytes();
    stream.write_all(&[&[tag][..], &length, body].concat()).ok()?;
    stream.flush().ok()
}

fn wrong(stream: &mut dyn Stream, code: &str, text: &str) -> Option<()> {
    say(stream, b'E', format!("SERROR\0C{code}\0M{text}\0\0").as_bytes())
}

/// Signs the user in as the script wants it; none where it does not.
fn let_in(scene: &Scene, stream: &mut dyn Stream) -> Option<()> {
    let auth = |kind: i32, rest: &[u8]| [&kind.to_be_bytes()[..], rest].concat();
    let is_right = match scene.entry {
        Entry::Open => true,
        Entry::Shut(code) => {
            wrong(stream, code, &format!("{:?}", scene.said.lines.lock().unwrap()))?;
            return None;
        }
        Entry::Cleartext => {
            say(stream, b'R', &auth(3, b""))?;
            hear(stream)?.1 == format!("{PASSWORD}\0").as_bytes()
        }
        Entry::Md5 => {
            say(stream, b'R', &auth(5, b"salt"))?;
            let right = md5_hash(USER.as_bytes(), PASSWORD.as_bytes(), *b"salt");
            hear(stream)?.1 == format!("{right}\0").as_bytes()
        }
        Entry::Scram | Entry::Impostor => {
            say(stream, b'R', &auth(10, b"SCRAM-SHA-256-PLUS\0SCRAM-SHA-256\0\0"))?;
            let (_, first) = hear(stream)?;
            let first = String::from_utf8(first.get(b"SCRAM-SHA-256\0".len() + 4..)?.to_vec()).ok()?;
            let bare = first.strip_prefix("n,,")?.to_owned();
            let nonce = bare.split_once("r=")?.1.to_owned();
            let server = format!("r={nonce}more,s={},i=4096", STANDARD.encode(b"salty"));
            say(stream, b'R', &auth(11, server.as_bytes()))?;
            let last = String::from_utf8(hear(stream)?.1).ok()?;
            let (without, proof) = last.split_once(",p=")?;
            let (right, signature) = scram(&format!("{bare},{server},{without}"));
            if scene.entry == Entry::Scram && proof == right {
                say(stream, b'R', &auth(12, format!("v={signature}").as_bytes()))?;
            }
            scene.entry == Entry::Impostor || proof == right
        }
    };
    if !is_right {
        wrong(stream, "28P01", &format!("not {PASSWORD}"))?;
        return None;
    }
    say(stream, b'R', &auth(0, b""))?;
    say(stream, b'S', b"server_version\x0018\0")?;
    say(stream, b'Z', b"I")
}

/// The proof of a client that knows the password and the signature of a server that does.
fn scram(said: &str) -> (String, String) {
    let mut salted = [0; 32];
    let rounds = NonZeroU32::new(4096).unwrap();
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        b"salty",
        PASSWORD.as_bytes(),
        &mut salted,
    );
    let sign = |key: &[u8], text: &[u8]| hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), text);
    let key = sign(&salted, b"Client Key");
    let stored = digest::digest(&digest::SHA256, key.as_ref());
    let signature = sign(stored.as_ref(), said.as_bytes());
    let both = key.as_ref().iter().zip(signature.as_ref());
    let proof: Vec<u8> = both.map(|(a, b)| a ^ b).collect();
    let server = sign(&salted, b"Server Key");
    let server = sign(server.as_ref(), said.as_bytes());
    (STANDARD.encode(proof), STANDARD.encode(server))
}

fn reply(scene: &Scene, sql: &str) -> Reply {
    let found = scene.script.iter().find(|(begin, _)| sql.starts_with(begin));
    match sql.split([' ', ';']).next().unwrap_or_default() {
        _ if found.is_some() => found.unwrap().1.clone(),
        "BEGIN" => Reply::Done("BEGIN"),
        "COMMIT" => Reply::Ends("COMMIT"),
        "ROLLBACK" => Reply::Ends("ROLLBACK"),
        "SET" => Reply::Done("SET"),
        _ if sql.contains("pg_has_role") => Reply::Rows(&["rolname"], Vec::new()),
        _ => Reply::Rows(&["n"], vec![vec![Some("1".into())]]),
    }
}

fn serve(scene: &Scene, stream: &mut dyn Stream) -> Option<()> {
    let mut prepared = Reply::Done("");
    let (mut status, mut skips) = (b'I', false);
    loop {
        let (tag, body) = hear(stream)?;
        let texts: Vec<&[u8]> = body.split(|byte| *byte == 0).collect();
        let text = |at: usize| String::from_utf8_lossy(texts.get(at).copied().unwrap_or_default()).into_owned();
        match tag {
            b'Q' => {
                note(scene, format!("query {}", text(0)));
                prepared = reply(scene, &text(0));
                describe(stream, &prepared)?;
                carry_out(stream, &prepared, 0)?;
                status = if matches!(prepared, Reply::Ends(_)) { b'I' } else { b'T' };
                say(stream, b'Z', &[status])?;
            }
            b'S' => {
                skips = false;
                say(stream, b'Z', &[status])?;
            }
            b'X' => {
                note(scene, "terminate".into());
                return None;
            }
            _ if skips => {}
            b'P' => {
                note(scene, format!("parse {}", text(1)));
                prepared = reply(scene, &text(1));
                if let Reply::Wrong(code, why) = prepared {
                    skips = true;
                    status = b'E';
                    wrong(stream, code, why)?;
                } else {
                    say(stream, b'1', b"")?;
                }
            }
            b'D' => {
                say(stream, b't', &[0, 0])?;
                if !matches!(prepared, Reply::Rows(..) | Reply::Huge(_)) {
                    say(stream, b'n', b"")?;
                }
                describe(stream, &prepared)?;
            }
            b'B' => {
                note(scene, format!("bind {}", bound(&body)?.join("|")));
                say(stream, b'2', b"")?;
            }
            b'E' => {
                let most = body.get(1..5)?.try_into().ok().map(i32::from_be_bytes)?;
                note(scene, format!("execute {most}"));
                carry_out(stream, &prepared, usize::try_from(most).ok()?)?;
                if matches!(prepared, Reply::Ends(_)) {
                    status = b'I';
                }
            }
            _ => return None,
        }
    }
}

/// The values of a bind message, whose names are empty and which counts no formats.
fn bound(body: &[u8]) -> Option<Vec<String>> {
    let mut rest = body.get(4..)?;
    let count = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
    rest = rest.get(2..)?;
    let mut values = Vec::new();
    for _ in 0..count {
        let length = i32::from_be_bytes(rest.get(..4)?.try_into().ok()?);
        rest = rest.get(4..)?;
        let Ok(length) = usize::try_from(length) else {
            values.push("NULL".into());
            continue;
        };
        values.push(String::from_utf8_lossy(rest.get(..length)?).into_owned());
        rest = rest.get(length..)?;
    }
    Some(values)
}

fn describe(stream: &mut dyn Stream, reply: &Reply) -> Option<()> {
    let names: &[&str] = match reply {
        Reply::Rows(names, _) => names,
        Reply::Huge(_) => &["n"],
        _ => return Some(()),
    };
    let mut body = u16::try_from(names.len()).ok()?.to_be_bytes().to_vec();
    for name in names {
        body.extend(name.as_bytes());
        // A text of no table, by its number, length, modifier and format.
        body.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 25, 255, 255, 255, 255, 255, 255, 0, 0]);
    }
    say(stream, b'T', &body)
}

/// Sends what the statement brings, at most `most` rows unless that is 0; none for a server that is gone.
fn carry_out(stream: &mut dyn Stream, reply: &Reply, most: usize) -> Option<()> {
    match reply {
        Reply::Rows(_, rows) => {
            let sent = if most == 0 { rows.len() } else { most.min(rows.len()) };
            for row in rows.iter().take(sent) {
                let mut body = u16::try_from(row.len()).ok()?.to_be_bytes().to_vec();
                for cell in row {
                    match cell {
                        Some(text) => {
                            body.extend(i32::try_from(text.len()).ok()?.to_be_bytes());
                            body.extend(text.as_bytes());
                        }
                        None => body.extend((-1_i32).to_be_bytes()),
                    }
                }
                say(stream, b'D', &body)?;
            }
            if most > 0 && rows.len() >= most {
                say(stream, b's', b"")
            } else {
                say(stream, b'C', format!("SELECT {sent}\0").as_bytes())
            }
        }
        Reply::Done(tag) | Reply::Ends(tag) => say(stream, b'C', format!("{tag}\0").as_bytes()),
        Reply::Wrong(code, why) => wrong(stream, code, why),
        Reply::Gone => None,
        Reply::Huge(length) => {
            stream.write_all(&[&b"D"[..], &length.to_be_bytes()].concat()).ok()?;
            stream.flush().ok()
        }
        Reply::Copies => say(stream, b'G', &[0, 0, 0]),
    }
}
