//! The few commands of IMAP (RFC 3501) that reading takes. None of them changes anything: folders are opened with
//! EXAMINE and mails fetched with BODY.PEEK, so nothing is marked as read.

mod syntax;

use std::ops::ControlFlow;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_net::Reaches;

use super::line::{Dial, Line, Secured, too_long};
use super::{Account, before_sign_in, lost};
use crate::mcp::{Challenge, Failure};
use syntax::{Item, announced, folder_name, items, quoted, read_folder_name};

/// The most a server may say to a command that fetches no mail.
const TALK: usize = 8 * 1024 * 1024;
/// How many folders are listed.
const FOLDERS: usize = 500;

/// A command in the pieces it is sent in; before each but the first, the server has to ask for more.
pub(super) struct Command {
    pieces: Vec<Vec<u8>>,
}

impl Command {
    pub(super) fn new(words: &str) -> Command {
        Command {
            pieces: vec![words.as_bytes().to_vec()],
        }
    }

    pub(super) fn words(&mut self, words: &str) {
        if let Some(last) = self.pieces.last_mut() {
            last.extend_from_slice(words.as_bytes());
        }
    }

    /// Adds a space and `text` as one string, whatever stands in it.
    pub(super) fn text(&mut self, text: &str) {
        if let Some(quoted) = quoted(text) {
            self.words(&format!(" {quoted}"));
        } else {
            self.words(&format!(" {{{}}}\r\n", text.len()));
            self.pieces.push(text.as_bytes().to_vec());
        }
    }
}

/// How a command ended, with the code a server may give, such as `UNAVAILABLE`.
enum Ended {
    Ok,
    No(String),
    Bad,
}

/// A mail as it was fetched.
pub(super) struct Fetched<'a> {
    pub(super) uid: u32,
    /// How large the whole mail is, where the server said.
    pub(super) size: Option<u32>,
    pub(super) bytes: &'a [u8],
}

/// Whether the server at `account` lets the user in, with the connection that is then open.
pub(super) fn open(account: &Account<'_>, dial: &Dial, reaches: Reaches) -> Result<Session, Failure> {
    let host = account.server.host.as_str();
    let signed_in = || {
        let mut plain = dial.open(host, account.server.port, reaches)?;
        let line = if account.server.begins_plain()? {
            greeting(&mut plain)?;
            let ended = run(&mut plain, "s1", Command::new("STARTTLS"), TALK, &mut |_| {})?;
            if !matches!(ended, Ended::Ok) {
                return Err(Failure::Refused(format!("{host} offers no encryption")));
            }
            plain.secure(dial, host)?
        } else {
            let mut line = plain.secure(dial, host)?;
            greeting(&mut line)?;
            line
        };
        let mut session = Session { line, next: 0 };
        session.sign_in(account.user, account.password)?;
        Ok(session)
    };
    signed_in().map_err(before_sign_in)
}

/// Waits for a server that is ready for a sign-in.
fn greeting<S: std::io::Read + std::io::Write>(line: &mut Line<S>) -> Result<(), Failure> {
    let mut left = TALK;
    let answer = answer(line, &mut left)?;
    if starts_with(&answer, "* OK") {
        Ok(())
    } else {
        Err(Failure::Refused("the mail server turned the connection away".into()))
    }
}

pub(super) struct Session {
    line: Line<Secured>,
    next: u32,
}

impl Session {
    fn run(&mut self, command: Command, most: usize, each: &mut dyn FnMut(&[u8])) -> Result<Ended, Failure> {
        self.next += 1;
        run(&mut self.line, &format!("a{}", self.next), command, most, each)
    }

    fn sign_in(&mut self, user: &str, password: &str) -> Result<(), Failure> {
        let mut can = Vec::new();
        self.run(Command::new("CAPABILITY"), TALK, &mut |answer| {
            if starts_with(answer, "* CAPABILITY") {
                let words = String::from_utf8_lossy(answer).to_ascii_uppercase();
                can.extend(words.split_ascii_whitespace().map(str::to_owned));
            }
        })?;
        let has = |word: &str| can.iter().any(|can| can == word);
        let command = if has("AUTH=PLAIN") {
            let mut command = Command::new("AUTHENTICATE PLAIN\r\n");
            let both = STANDARD.encode(format!("\0{user}\0{password}"));
            command.pieces.push(both.into_bytes());
            command
        } else if !has("LOGINDISABLED") && user.is_ascii() && password.is_ascii() {
            let mut command = Command::new("LOGIN");
            command.text(user);
            command.text(password);
            command
        } else {
            let why = "the mail server offers no way to sign in with this password";
            return Err(Failure::Refused(why.into()));
        };
        match self.run(command, TALK, &mut |_| {})? {
            Ended::Ok => Ok(()),
            Ended::No(code) if matches!(code.as_str(), "UNAVAILABLE" | "INUSE" | "LIMIT" | "SERVERBUG") => {
                Err(Failure::Busy(None))
            }
            Ended::No(_) => Err(Failure::SignIn(Challenge::default())),
            Ended::Bad => Err(Failure::Refused(
                "the mail server did not understand the sign-in".into(),
            )),
        }
    }

    /// Opens `folder` for reading alone and gives the number its UIDs hold for.
    pub(super) fn examine(&mut self, folder: &str) -> Result<u32, Failure> {
        let mut command = Command::new("EXAMINE");
        command.text(&folder_name(folder));
        let mut validity = None;
        let ended = self.run(command, TALK, &mut |answer| {
            let text = String::from_utf8_lossy(answer).to_ascii_uppercase();
            let number = text
                .strip_prefix("* OK [UIDVALIDITY ")
                .and_then(|rest| rest.split(']').next());
            validity = number.and_then(|number| number.trim().parse().ok()).or(validity);
        })?;
        done(&ended, "the mail server cannot open this folder")?;
        validity.ok_or_else(|| Failure::Malformed("the mail server numbers no mails in this folder".into()))
    }

    /// The UIDs of the mails that fit `criteria`, the newest first.
    pub(super) fn search(&mut self, criteria: Command) -> Result<Vec<u32>, Failure> {
        let mut found: Vec<u32> = Vec::new();
        let ended = self.run(criteria, TALK, &mut |answer| {
            if starts_with(answer, "* SEARCH") {
                let words = String::from_utf8_lossy(answer);
                found.extend(
                    words
                        .split_ascii_whitespace()
                        .filter_map(|word| word.parse::<u32>().ok()),
                );
            }
        })?;
        done(&ended, "the mail server cannot search for this")?;
        found.sort_unstable_by(|one, other| other.cmp(one));
        found.dedup();
        Ok(found)
    }

    /// Hands `each` the `section` of the mails with these UIDs, of which the server may send `most` bytes in all.
    pub(super) fn fetch(
        &mut self,
        uids: &[u32],
        section: &str,
        most: usize,
        each: &mut dyn FnMut(&Fetched<'_>),
    ) -> Result<(), Failure> {
        if uids.is_empty() {
            return Ok(());
        }
        let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let command = Command::new(&format!("UID FETCH {set} (RFC822.SIZE BODY.PEEK{section})"));
        let ended = self.run(command, most, &mut |answer| {
            let read = items(answer);
            let fetched = read.as_deref().and_then(fetched);
            if let Some(fetched) = fetched.filter(|fetched| uids.contains(&fetched.uid)) {
                each(&fetched);
            }
        })?;
        done(&ended, "the mail server cannot give this mail")
    }

    pub(super) fn folders(&mut self) -> Result<Vec<String>, Failure> {
        let mut folders = Vec::new();
        let ended = self.run(Command::new("LIST \"\" \"*\""), TALK, &mut |answer| {
            let name = items(answer).as_deref().and_then(listed);
            folders.extend(name.filter(|_| folders.len() < FOLDERS));
        })?;
        done(&ended, "the mail server cannot list the folders")?;
        Ok(folders)
    }

    /// Takes leave, which nothing depends on any more.
    pub(super) fn end(mut self) {
        if let Err(failure) = self.run(Command::new("LOGOUT"), TALK, &mut |_| {}) {
            super::left_badly(&failure);
        }
    }
}

fn done(ended: &Ended, why: &str) -> Result<(), Failure> {
    match ended {
        Ended::Ok => Ok(()),
        Ended::No(_) | Ended::Bad => Err(Failure::Refused(why.to_owned())),
    }
}

/// What `* 4 FETCH (UID 7 RFC822.SIZE 9 BODY[] {9} …)` brings; none for one without a mail.
fn fetched<'a>(answer: &'a [Item<'a>]) -> Option<Fetched<'a>> {
    let [_, _, fetch, Item::List(fields), ..] = answer else {
        return None;
    };
    if !fetch.is("FETCH") {
        return None;
    }
    let (pairs, _) = fields.as_chunks::<2>();
    let number = |name: &str| {
        pairs
            .iter()
            .find(|[key, _]| key.is(name))
            .and_then(|[_, value]| value.number())
    };
    let is_body = |key: &Item<'_>| matches!(key, Item::Atom(atom) if atom.to_ascii_uppercase().starts_with(b"BODY["));
    Some(Fetched {
        uid: number("UID")?,
        size: number("RFC822.SIZE"),
        bytes: pairs.iter().find(|[key, _]| is_body(key))?[1].bytes()?,
    })
}

/// The name in `* LIST (\HasNoChildren) "/" "INBOX"`; none for a folder that holds no mails itself.
fn listed(answer: &[Item<'_>]) -> Option<String> {
    let [_, list, Item::List(flags), _, name, ..] = answer else {
        return None;
    };
    let is_empty = flags
        .iter()
        .any(|flag| flag.is("\\Noselect") || flag.is("\\NonExistent"));
    if !list.is("LIST") || is_empty {
        return None;
    }
    Some(read_folder_name(std::str::from_utf8(name.bytes()?).ok()?))
}

fn starts_with(answer: &[u8], words: &str) -> bool {
    (answer.get(..words.len())).is_some_and(|start| start.eq_ignore_ascii_case(words.as_bytes()))
}

/// Sends `command` as `tag` and hands `each` what the server answers before it says how the command ended.
fn run<S: std::io::Read + std::io::Write>(
    line: &mut Line<S>,
    tag: &str,
    command: Command,
    most: usize,
    each: &mut dyn FnMut(&[u8]),
) -> Result<Ended, Failure> {
    let mut left = most;
    let count = command.pieces.len();
    for (index, piece) in command.pieces.into_iter().enumerate() {
        let mut sent = if index == 0 {
            format!("{tag} ").into_bytes()
        } else {
            Vec::new()
        };
        sent.extend(piece);
        if index + 1 == count {
            sent.extend(b"\r\n");
        }
        line.write(&sent).map_err(|error| lost(&error))?;
        if index + 1 < count
            && let ControlFlow::Break(ended) = until(line, tag, true, &mut left, each)?
        {
            return Ok(ended);
        }
    }
    loop {
        if let ControlFlow::Break(ended) = until(line, tag, false, &mut left, each)? {
            return Ok(ended);
        }
    }
}

/// Reads on until the command `tag` ended or, where it `has_more`, the server asks for the rest.
fn until<S: std::io::Read + std::io::Write>(
    line: &mut Line<S>,
    tag: &str,
    has_more: bool,
    left: &mut usize,
    each: &mut dyn FnMut(&[u8]),
) -> Result<ControlFlow<Ended>, Failure> {
    loop {
        let answer = answer(line, left)?;
        if answer.starts_with(b"+") {
            if has_more {
                return Ok(ControlFlow::Continue(()));
            }
            return Err(Failure::Malformed("the mail server asks for more than there is".into()));
        }
        let own = (answer.strip_prefix(tag.as_bytes())).and_then(|rest| rest.strip_prefix(b" "));
        if let Some(own) = own {
            return ended(own).map(ControlFlow::Break);
        }
        each(&answer);
    }
}

fn ended(answer: &[u8]) -> Result<Ended, Failure> {
    let text = String::from_utf8_lossy(answer).to_ascii_uppercase();
    let mut words = text.split_ascii_whitespace();
    match words.next() {
        Some("OK") => Ok(Ended::Ok),
        Some("NO") => {
            let code = words.next().and_then(|word| word.strip_prefix('['));
            Ok(Ended::No(code.unwrap_or_default().trim_end_matches(']').to_owned()))
        }
        Some("BAD") => Ok(Ended::Bad),
        _ => Err(Failure::Malformed("the mail server does not speak IMAP".into())),
    }
}

/// One answer with the literals in it, which count against what is `left`.
fn answer<S: std::io::Read + std::io::Write>(line: &mut Line<S>, left: &mut usize) -> Result<Vec<u8>, Failure> {
    let mut answer = Vec::new();
    let mut start = 0;
    loop {
        line.line(&mut answer, *left).map_err(|error| lost(&error))?;
        let read = answer.get(start..).unwrap_or_default();
        *left = left.saturating_sub(read.len());
        // What a server says in words may end like a literal without being one.
        let in_words = ["* OK", "* NO", "* BAD", "* BYE", "+"]
            .iter()
            .any(|words| starts_with(&answer, words));
        let Some(size) = announced(read).filter(|_| !in_words && answer.starts_with(b"*")) else {
            return Ok(answer);
        };
        *left = left.checked_sub(size).ok_or_else(|| lost(&too_long()))?;
        line.exactly(&mut answer, size).map_err(|error| lost(&error))?;
        start = answer.len();
    }
}
