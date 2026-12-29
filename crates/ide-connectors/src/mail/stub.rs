//! Mail servers for the tests, on the loopback and with a certificate of their own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig, ServerConnection, StreamOwned};

use super::line::{Dial, provider};
use crate::wire::{MailServer, Mailbox, Tls};

pub(crate) const HOST: &str = "127.0.0.1";
pub(crate) const USER: &str = "ann";
pub(crate) const PASSWORD: &str = "open \"sesame\" ä";

/// What the servers do other than usual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quirk {
    None,
    /// Neither knows STARTTLS.
    NoEncryption,
    /// They write on right behind the answer to STARTTLS, as somebody on the way could.
    Injects,
    /// They know no user and repeat what was sent.
    Refuses,
    /// They let nobody in for now.
    Overloaded,
    /// The one for sending is gone after this command.
    GoneAfter(&'static str),
    /// It answers so to this command.
    Answers(&'static str, &'static str),
    /// The one for reading answers a fetch with this.
    Fetched(&'static str),
}

/// Both servers of a mailbox, with all they were told.
pub(crate) struct Stub {
    pub(crate) mailbox: Mailbox,
    said: Arc<Mutex<Vec<String>>>,
    trusted: Arc<ClientConfig>,
}

struct Scene {
    said: Arc<Mutex<Vec<String>>>,
    config: Arc<ServerConfig>,
    /// The mails of the one folder with their UIDs.
    mails: Vec<(u32, String)>,
    tls: Tls,
    quirk: Quirk,
}

trait Stream: Read + Write {}
impl<S: Read + Write> Stream for S {}

type Lines = BufReader<Box<dyn Stream>>;

impl Stub {
    pub(crate) fn new(tls: Tls, quirk: Quirk, mails: &[(u32, &str)]) -> Stub {
        let (config, trusted) = certified();
        let said = Arc::new(Mutex::new(Vec::new()));
        let scene = Arc::new(Scene {
            said: said.clone(),
            config,
            mails: mails.iter().map(|(uid, mail)| (*uid, (*mail).to_owned())).collect(),
            tls,
            quirk,
        });
        let server = |port| MailServer {
            host: HOST.into(),
            port,
            tls,
        };
        Stub {
            mailbox: Mailbox {
                imap: server(serve(&scene, imap)),
                smtp: server(serve(&scene, smtp)),
                user: USER.into(),
                sender: "ann@example.com".into(),
                allowed: Vec::new(),
            },
            said,
            trusted,
        }
    }

    /// Reaches the servers and trusts their certificate.
    pub(crate) fn dial(&self) -> Dial {
        self.dialing()(Duration::from_secs(5))
    }

    pub(crate) fn dialing(&self) -> impl Fn(Duration) -> Dial + Send + Sync + use<> {
        let trusted = self.trusted.clone();
        move |silence| Dial::with(trusted.clone(), silence)
    }

    /// Every line the servers were told, each with `plain` before it where it was not encrypted.
    pub(crate) fn said(&self) -> Vec<String> {
        self.said.lock().unwrap().clone()
    }
}

/// A server on [`HOST`] with a certificate of its own, and a client that trusts it.
pub(crate) fn certified() -> (Arc<ServerConfig>, Arc<ClientConfig>) {
    let made = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let certificate = made.cert.der().clone();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    let config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], key)
        .unwrap();
    (Arc::new(config), trusts(certificate))
}

fn trusts(certificate: CertificateDer<'static>) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(certificate).unwrap();
    let trusted = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(trusted)
}

/// A client that trusts the certificate in `file`, for a real server of a test.
pub(crate) fn trusting(file: &str) -> Arc<ClientConfig> {
    trusts(CertificateDer::from_pem_file(file).unwrap())
}

/// Has `speak` answer every connection to a port of its own.
fn serve(scene: &Arc<Scene>, speak: fn(&Scene, &mut Lines, bool) -> Option<()>) -> u16 {
    let listener = TcpListener::bind((HOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let scene = scene.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            let scene = scene.clone();
            std::thread::spawn(move || meet(&scene, socket, speak));
        }
    });
    port
}

fn meet(scene: &Scene, socket: TcpStream, speak: fn(&Scene, &mut Lines, bool) -> Option<()>) {
    socket.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    if scene.tls == Tls::Starttls {
        let mut plain: Lines = BufReader::new(Box::new(socket.try_clone().unwrap()));
        if speak(scene, &mut plain, true).is_none() {
            // Otherwise the clone would keep the connection open.
            socket.shutdown(std::net::Shutdown::Both).ok();
            return;
        }
    }
    let tls = ServerConnection::new(scene.config.clone()).unwrap();
    let mut secured: Lines = BufReader::new(Box::new(StreamOwned::new(tls, socket)));
    speak(scene, &mut secured, false);
}

fn told(scene: &Scene, lines: &mut Lines, is_plain: bool) -> Option<String> {
    let mut line = String::new();
    lines.read_line(&mut line).ok().filter(|read| *read > 0)?;
    let line = line.trim_end_matches(['\r', '\n']).to_owned();
    let mark = if is_plain { "plain " } else { "" };
    scene.said.lock().unwrap().push(format!("{mark}{line}"));
    Some(line)
}

fn say(lines: &mut Lines, text: &str) -> Option<()> {
    let stream = lines.get_mut();
    stream.write_all(format!("{text}\r\n").as_bytes()).ok()?;
    stream.flush().ok()
}

/// Speaks IMAP; some once the client is to encrypt the connection, none at its end.
fn imap(scene: &Scene, lines: &mut Lines, is_plain: bool) -> Option<()> {
    if is_plain || scene.tls != Tls::Starttls {
        say(lines, "* OK ready")?;
    }
    loop {
        let line = told(scene, lines, is_plain)?;
        let (tag, command) = line.split_once(' ')?;
        let name = command.split(' ').next()?;
        match name {
            "STARTTLS" if scene.quirk == Quirk::NoEncryption => say(lines, &format!("{tag} BAD what"))?,
            "STARTTLS" if scene.quirk == Quirk::Injects => {
                return say(lines, &format!("{tag} OK go\r\n* CAPABILITY LOGIN"));
            }
            "STARTTLS" => return say(lines, &format!("{tag} OK go")),
            "CAPABILITY" => say(lines, &format!("* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\n{tag} OK"))?,
            "AUTHENTICATE" => {
                say(lines, "+ ")?;
                let sent = told(scene, lines, is_plain)?;
                let right = STANDARD.encode(format!("\0{USER}\0{PASSWORD}"));
                let answer = match scene.quirk {
                    Quirk::Refuses => format!("NO wrong password {PASSWORD} {sent}"),
                    Quirk::Overloaded => "NO [UNAVAILABLE] later".to_owned(),
                    _ if sent == right => "OK in".to_owned(),
                    _ => "NO who".to_owned(),
                };
                say(lines, &format!("{tag} {answer}"))?;
            }
            "EXAMINE" => {
                let known = command.ends_with("\"INBOX\"") || command.ends_with("\"Entw&APw-rfe\"");
                let answer = if known { "OK [READ-ONLY] open" } else { "NO nothing" };
                say(
                    lines,
                    &format!("* 3 EXISTS\r\n* OK [UIDVALIDITY 77] valid {{5}}\r\n{tag} {answer}"),
                )?;
            }
            "LIST" => say(
                lines,
                &format!(
                    "* LIST (\\HasNoChildren) \"/\" INBOX\r\n* LIST (\\Noselect) \"/\" \"All\"\r\n\
                     * LIST () \"/\" \"Entw&APw-rfe\"\r\n* LIST () NIL {{3}}\r\na\"b\r\n{tag} OK"
                ),
            )?,
            "UID" if command.starts_with("UID SEARCH") => {
                if command.ends_with('}') {
                    say(lines, "+ more")?;
                    told(scene, lines, is_plain)?;
                }
                let uids: Vec<String> = scene.mails.iter().map(|(uid, _)| uid.to_string()).collect();
                say(lines, &format!("* SEARCH {}\r\n{tag} OK", uids.join(" ")))?;
            }
            "UID" => {
                fetch(scene, lines, command)?;
                say(lines, &format!("{tag} OK"))?;
            }
            "LOGOUT" => {
                say(lines, &format!("* BYE\r\n{tag} OK"))?;
                return None;
            }
            _ => say(lines, &format!("{tag} BAD {name}"))?,
        }
    }
}

fn fetch(scene: &Scene, lines: &mut Lines, command: &str) -> Option<()> {
    if let Quirk::Fetched(answer) = scene.quirk {
        return say(lines, answer);
    }
    let asked: Vec<&str> = command.split(' ').nth(2)?.split(',').collect();
    for (uid, mail) in &scene.mails {
        if asked.contains(&uid.to_string().as_str()) {
            let (section, part) = if command.contains("HEADER.FIELDS") {
                let head = mail
                    .lines()
                    .filter(|line| line.starts_with("From:"))
                    .collect::<Vec<_>>();
                ("[HEADER.FIELDS (FROM)]", format!("{}\r\n\r\n", head.join("\r\n")))
            } else {
                ("[]<0>", mail.clone())
            };
            let size = mail.len();
            let count = part.len();
            say(
                lines,
                &format!("* 1 FETCH (UID {uid} RFC822.SIZE {size} BODY{section} {{{count}}}\r\n{part})"),
            )?;
        }
    }
    Some(())
}

/// Speaks SMTP; some once the client is to encrypt the connection, none at its end.
fn smtp(scene: &Scene, lines: &mut Lines, is_plain: bool) -> Option<()> {
    if is_plain || scene.tls != Tls::Starttls {
        say(lines, "220 ready")?;
    }
    loop {
        let line = told(scene, lines, is_plain)?;
        let name = line.split([' ', ':']).next()?;
        match scene.quirk {
            Quirk::GoneAfter(last) if last == name => return None,
            Quirk::Answers(to, answer) if to == name => {
                say(lines, answer)?;
                continue;
            }
            _ => {}
        }
        match name {
            "EHLO" => say(lines, "250-me\r\n250-AUTH LOGIN PLAIN\r\n250 STARTTLS")?,
            "STARTTLS" if scene.quirk == Quirk::NoEncryption => say(lines, "502 what")?,
            "STARTTLS" if scene.quirk == Quirk::Injects => return say(lines, "220 go\r\n250 AUTH PLAIN"),
            "STARTTLS" => return say(lines, "220 go"),
            "AUTH" if scene.quirk == Quirk::Refuses => say(lines, &format!("535 not {PASSWORD} {line}"))?,
            "AUTH" => say(lines, "235 in")?,
            "MAIL" | "RCPT" => say(lines, "250 fine")?,
            "DATA" => {
                say(lines, "354 go on")?;
                while told(scene, lines, is_plain)? != "." {}
                match scene.quirk {
                    Quirk::GoneAfter(".") => return None,
                    Quirk::Answers(".", answer) => say(lines, answer)?,
                    _ => say(lines, "250 taken")?,
                }
            }
            "QUIT" => {
                say(lines, "221 bye")?;
                return None;
            }
            _ => say(lines, "500 what")?,
        }
    }
}
