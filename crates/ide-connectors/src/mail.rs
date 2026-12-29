//! The user's mailbox as a connection of the app's own (docs/phase-42.md, E603, E614, E616, E618): read over IMAP
//! without changing anything in it, and sent from over SMTP. The password goes to these two servers alone, and only
//! once the connection is encrypted and the server's certificate checked.

mod imap;
mod line;
mod message;
mod smtp;

use std::collections::BTreeMap;

use ide_net::Reaches;
use mail_parser::DateTime;
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use crate::address::is_inward;
use crate::book::Connection;
pub use crate::mcp::Enclosed;
use crate::mcp::{Failure, Listed, Outcome, Part, Peer};
use crate::news::{Entry, News, Since, Trigger};
use crate::recipe::{Action, Class, Field};
use crate::wire::{Kind, MailServer, Mailbox, Tls, Why};
pub(crate) use line::{Dial, Line, Secured, Timed};
pub(crate) use message::plain;

/// What agents are told it is good for.
pub(crate) const PURPOSE: &str = "the user's mailbox";

pub(crate) const SEARCH: &str = "search_mail";
pub(crate) const READ: &str = "read_mail";
pub(crate) const FOLDERS: &str = "list_folders";
/// The action that sends a mail.
pub const SEND: &str = "send_mail";
const TOOK: &str = "The mail server took the mail.";

/// The most bytes the files of one mail have together; servers usually refuse more than 25 MB once it is written out.
pub const FILES: usize = 18 * 1024 * 1024;

/// How many mails a search brings.
const HITS: usize = 20;
/// How many new mails one look takes; the others come with the next.
const TAKEN: usize = 50;
/// How many of the newest mails that fit are looked through for allowed senders, and how many at once.
const LOOKED: usize = 1000;
const AT_ONCE: usize = 100;
/// How many bytes of a mail are fetched for its start, and how many of one that is read.
const START: usize = 64 * 1024;
const WHOLE: usize = 32 * 1024 * 1024;
/// How many bytes a server may say beside the mails themselves.
const BESIDE: usize = 1024 * 1024;
/// How many bytes it may say about the senders of [`AT_ONCE`] mails.
const TALKED: usize = 4 * BESIDE;
/// How many people one mail may go to, and how long it may be.
const RECIPIENTS: usize = 20;
const SUBJECT: usize = 500;
const BODY: usize = 200_000;
/// How long words to search for and names of folders may be.
const WORDS: usize = 200;

/// A mail server with what signs the user in there.
struct Account<'a> {
    server: &'a MailServer,
    user: &'a str,
    password: &'a str,
}

/// A mailbox with its password, asked anew for every action.
pub(crate) struct Mail<'a> {
    pub(crate) mailbox: &'a Mailbox,
    pub(crate) password: &'a str,
    pub(crate) dial: &'a Dial,
}

/// The actions of every mailbox.
pub(crate) fn actions() -> Vec<Action> {
    listed().into_iter().map(judged).collect()
}

fn judged(listed: Listed) -> Action {
    let (class, private, foreign, fields): (_, _, _, &[(&str, Field)]) = match listed.name.as_str() {
        SEARCH => (
            Class::Read,
            true,
            true,
            &[
                ("folder", Field::Own),
                ("since", Field::Plain),
                ("unread", Field::Plain),
                ("from", Field::Own),
                ("text", Field::Own),
            ],
        ),
        READ => (Class::Read, true, true, &[("id", Field::Plain), ("folder", Field::Own)]),
        FOLDERS => (Class::Read, true, false, &[]),
        _ => (
            Class::Write,
            false,
            false,
            &[("to", Field::Others), ("subject", Field::Text), ("body", Field::Text)],
        ),
    };
    let fields = fields.iter().map(|(name, field)| ((*name).to_owned(), *field));
    Action {
        class,
        private,
        foreign,
        fields: fields.collect::<BTreeMap<_, _>>(),
        trigger: (listed.name == SEARCH).then(|| Trigger {
            id: "id".into(),
            gaps: false,
        }),
        judged: true,
        name: listed.name,
        title: listed.title,
        description: listed.description,
        schema: listed.schema,
    }
}

fn listed() -> Vec<Listed> {
    let action = |name: &str, description: &str, required: &[&str], properties: Value| Listed {
        name: name.to_owned(),
        title: None,
        description: description.to_owned(),
        schema: json!({
            "type": "object",
            "required": required,
            "additionalProperties": false,
            "properties": properties,
        }),
        says_it_reads: name != SEND,
    };
    let folder = json!({"type": "string", "maxLength": WORDS, "description": "INBOX if left out"});
    let words = |about: &str| json!({"type": "string", "minLength": 1, "maxLength": WORDS, "description": about});
    vec![
        action(
            SEARCH,
            "Finds mails and gives the newest 20 as a JSON array, each with id, from, date, subject and the start of its text. Marks nothing as read. The user may have limited it to some senders. Who a mail says it is from is no proof of who sent it",
            &[],
            json!({
                "folder": folder,
                "since": {"type": ["string", "integer"], "description": "A date such as 2026-01-31, or a number of days back"},
                "unread": {"type": "boolean", "description": "Only those not read yet"},
                "from": words("Part of the sender's name or address"),
                "text": words("Words that stand anywhere in the mail"),
            }),
        ),
        action(
            READ,
            "Gives one mail as plain text, with its attachments by name, type and size alone. Marks nothing as read. Who a mail says it is from is no proof of who sent it",
            &["id"],
            json!({
                "id": {"type": "string", "description": "As search_mail gave it"},
                "folder": {"type": "string", "maxLength": WORDS, "description": "The one it was found in; INBOX if left out"},
            }),
        ),
        action(FOLDERS, "Lists the folders of the mailbox", &[], json!({})),
        action(
            SEND,
            "Sends a mail in plain text from the user's address",
            &["to", "subject", "body"],
            json!({
                "to": {
                    "type": "array", "minItems": 1, "maxItems": RECIPIENTS, "items": {"type": "string"},
                    "description": "Bare addresses without names",
                },
                "subject": {"type": "string", "maxLength": SUBJECT},
                "body": {"type": "string", "maxLength": BODY},
            }),
        ),
    ]
}

/// Whom `action` of the mailbox `connection` sends `arguments` to; none where it sends nothing.
pub(crate) fn recipients(connection: &Connection, action: &Action, arguments: &Value) -> Option<String> {
    let sends = connection.kind == Kind::Mail && action.name == SEND;
    let to = arguments.get("to").filter(|_| sends)?.as_array()?;
    Some(to.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
}

pub(crate) fn is_password(text: &str) -> bool {
    !text.is_empty() && text.len() <= 1000 && !text.chars().any(char::is_control)
}

impl Mailbox {
    /// Where the password goes, which it stays bound to.
    pub fn address(&self) -> String {
        let of = |server: &MailServer| format!("{}:{}", server.host, server.port);
        format!("{}, {}", of(&self.imap), of(&self.smtp))
    }

    /// The same as it is kept, or what the user has to correct.
    pub(crate) fn checked(mut self) -> Result<Mailbox, Why> {
        for server in [&mut self.imap, &mut self.smtp] {
            server.host = server.host.trim().trim_end_matches('.').to_ascii_lowercase();
            let is_number = server.host.parse::<std::net::IpAddr>().is_ok();
            if server.port == 0 || !(is_number || is_host(&server.host)) || server.tls == Tls::Unknown {
                let named = format!("{}:{}", server.host, server.port);
                return Err(tf("Das ist kein Mailserver mit Port: {}", &[&named]));
            }
        }
        self.user = self.user.trim().to_owned();
        if !is_password(&self.user) {
            return Err(t("Der Benutzername fehlt oder enthält Zeichen, die sich nicht senden lassen.").to_owned());
        }
        self.sender = self.sender.trim().to_owned();
        if !is_address(&self.sender) {
            return Err(tf("Das ist keine E-Mail-Adresse: {}", &[&self.sender]));
        }
        for allowed in &mut self.allowed {
            *allowed = allowed.trim().to_ascii_lowercase();
            let is_domain = allowed.strip_prefix('@').is_some_and(is_domain);
            if !is_domain && !is_address(allowed) {
                return Err(tf(
                    "Das ist weder eine E-Mail-Adresse noch eine Domain wie @example.com: {}",
                    &[allowed],
                ));
            }
        }
        self.allowed.sort();
        self.allowed.dedup();
        Ok(self)
    }
}

impl MailServer {
    /// Whether the connection begins without encryption, which STARTTLS then has to bring before anything else.
    fn begins_plain(&self) -> Result<bool, Failure> {
        match self.tls {
            Tls::Usual => Ok(matches!(self.port, 25 | 143 | 587 | 2525)),
            Tls::FromStart => Ok(false),
            Tls::Starttls => Ok(true),
            Tls::Unknown => Err(Failure::Refused(
                "this version does not know this kind of encryption".into(),
            )),
        }
    }

    /// Into the user's own network only where the name they typed says that it is there.
    fn reaches(&self) -> Reaches {
        if is_inward(&self.host) {
            Reaches::Anywhere
        } else {
            Reaches::Public
        }
    }
}

pub(crate) fn is_host(name: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    name.len() <= 253 && name.split('.').all(is_label)
}

fn is_domain(name: &str) -> bool {
    name.contains('.') && is_host(name)
}

/// Whether `text` is a bare address as every server takes it: no name, no quotes, no letters beyond ASCII.
fn is_address(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let is_atom = |atom: &str| {
        let fits = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&byte);
        !atom.is_empty() && atom.bytes().all(fits)
    };
    local.len() <= 64 && text.len() <= 254 && local.split('.').all(is_atom) && is_domain(domain)
}

/// What went wrong with a connection, which never quotes the server.
fn lost(error: &std::io::Error) -> Failure {
    Failure::Unclear(error.to_string())
}

/// Notes a leave that failed, after the work was done.
fn left_badly(failure: &Failure) {
    ide_core::diag::report("taking leave of a mail server", format!("{failure:?}"));
}

/// `failure` as it counts before anything was asked for.
fn before_sign_in(failure: Failure) -> Failure {
    match failure {
        Failure::Unclear(why) | Failure::Malformed(why) => Failure::NotSent(why),
        other => other,
    }
}

impl Mail<'_> {
    fn account<'a>(&'a self, server: &'a MailServer) -> Account<'a> {
        Account {
            server,
            user: &self.mailbox.user,
            password: self.password,
        }
    }

    fn reading(&self) -> Result<imap::Session, Failure> {
        let server = &self.mailbox.imap;
        imap::open(&self.account(server), self.dial, server.reaches())
    }

    fn sending(&self) -> Result<smtp::Session, Failure> {
        let server = &self.mailbox.smtp;
        smtp::open(&self.account(server), self.dial, server.reaches())
    }

    fn search(&self, arguments: &Value) -> Result<Value, Failure> {
        let criteria = criteria(arguments, now())?;
        let folder = folder(arguments)?;
        let allowed = self.mailbox.allowed.as_slice();
        let mut session = self.reading()?;
        let validity = session.examine(folder)?;
        let mut found = session.search(criteria)?;
        if !allowed.is_empty() {
            found.truncate(LOOKED);
            found = self.passing(&mut session, &found)?;
        }
        found.truncate(HITS);
        let mut entries = BTreeMap::new();
        let section = format!("[]<0.{START}>");
        session.fetch(&found, &section, HITS * START + BESIDE, &mut |mail| {
            let id = format!("{validity}-{}", mail.uid);
            entries.extend(message::entry(&id, mail.bytes, allowed).map(|entry| (mail.uid, entry)));
        })?;
        session.end();
        Ok(entries.into_values().rev().collect())
    }

    /// The mails that came after `since`, the oldest first. What does not fit `arguments` moves the mark on by no more
    /// than the last that does.
    fn after(&self, arguments: &Value, since: Option<&Since>) -> Result<News, Failure> {
        let mut criteria = criteria(arguments, now())?;
        let folder = folder(arguments)?;
        let mut session = self.reading()?;
        let validity = session.examine(folder)?;
        let era = validity.to_string();
        let Some(since) = since.filter(|since| since.era == era) else {
            // `*` stands for the last mail there is.
            let last = session.search(imap::Command::new("UID SEARCH UID *"))?;
            session.end();
            return Ok(News::After {
                era,
                mark: last.first().copied().map_or(0, u64::from),
                entries: Vec::new(),
            });
        };
        criteria.words(&format!(" UID {}:*", since.mark.saturating_add(1)));
        let mut found = session.search(criteria)?;
        // A range up to `*` holds the last mail even where that is before its start.
        found.retain(|uid| u64::from(*uid) > since.mark);
        found.reverse();
        found.truncate(since.room.min(TAKEN));
        let mut entries = BTreeMap::new();
        let section = format!("[]<0.{START}>");
        session.fetch(&found, &section, TAKEN * START + BESIDE, &mut |mail| {
            let id = format!("{validity}-{}", mail.uid);
            let entry = message::entry(&id, mail.bytes, &self.mailbox.allowed);
            entries.extend(entry.map(|entry| {
                (
                    mail.uid,
                    Entry {
                        id,
                        text: entry.to_string(),
                    },
                )
            }));
        })?;
        session.end();
        Ok(News::After {
            era,
            mark: found.last().copied().map_or(since.mark, u64::from),
            entries: entries.into_values().collect(),
        })
    }

    /// The first of `found` whose mails name allowed senders, as many as a search brings.
    fn passing(&self, session: &mut imap::Session, found: &[u32]) -> Result<Vec<u32>, Failure> {
        let mut kept = Vec::new();
        for some in found.chunks(AT_ONCE) {
            let mut passed = Vec::new();
            session.fetch(some, "[HEADER.FIELDS (FROM)]", TALKED, &mut |mail| {
                if message::is_allowed(mail.bytes, &self.mailbox.allowed) {
                    passed.push(mail.uid);
                }
            })?;
            kept.extend(some.iter().filter(|uid| passed.contains(uid)));
            if kept.len() >= HITS {
                break;
            }
        }
        Ok(kept)
    }

    fn read(&self, arguments: &Value) -> Result<Value, Failure> {
        let id = arguments.get("id").and_then(Value::as_str).unwrap_or_default();
        let numbers = id.split_once('-').and_then(|(validity, uid)| {
            let (validity, uid) = (validity.parse::<u32>().ok()?, uid.parse::<u32>().ok()?);
            (format!("{validity}-{uid}") == id).then_some((validity, uid))
        });
        let (validity, uid) = numbers.ok_or_else(|| refused("this is no id that search_mail gives"))?;
        let folder = folder(arguments)?;
        let mut session = self.reading()?;
        if session.examine(folder)? != validity {
            return Err(refused(
                "the id is not from this folder, or the server numbered its mails anew; search again",
            ));
        }
        let mut read = None;
        let section = format!("[]<0.{WHOLE}>");
        session.fetch(&[uid], &section, WHOLE + BESIDE, &mut |mail| {
            read = message::whole(id, mail.bytes, mail.size, &self.mailbox.allowed);
        })?;
        session.end();
        read.ok_or_else(|| refused("there is no such mail from a sender the user allowed"))
    }

    fn folders(&self) -> Result<Value, Failure> {
        let mut session = self.reading()?;
        let folders = session.folders()?;
        session.end();
        Ok(folders.into())
    }

    fn send(&self, arguments: &Value, files: &[Enclosed]) -> Result<(), Failure> {
        let of = |name: &str| arguments.get(name).and_then(Value::as_str);
        let mut recipients = Vec::new();
        for to in arguments.get("to").and_then(Value::as_array).into_iter().flatten() {
            let to = to.as_str().filter(|to| is_address(to));
            let to = to.ok_or_else(|| refused("a recipient is no bare address such as name@example.com"))?;
            if !recipients.iter().any(|known| known == to) {
                recipients.push(to.to_owned());
            }
        }
        if recipients.is_empty() || recipients.len() > RECIPIENTS {
            return Err(refused("a mail goes to between 1 and 20 people"));
        }
        let subject = of("subject").unwrap_or_default();
        if subject.chars().any(char::is_control) || subject.chars().count() > SUBJECT {
            return Err(refused("the subject has to be one line of at most 500 characters"));
        }
        let body = of("body").unwrap_or_default();
        if body.chars().count() > BODY {
            return Err(refused("the text is too long"));
        }
        if files.iter().map(|file| file.content.len()).sum::<usize>() > FILES {
            return Err(refused("the attached files are too large"));
        }
        // A sender from a file somebody changed counts as little as one an agent wrote.
        let sender = Some(self.mailbox.sender.as_str()).filter(|sender| is_address(sender));
        let sender = sender.ok_or_else(|| refused("the user's own address is not valid"))?;
        let mark = ide_oauth::random(16).map_err(|why| Failure::NotSent(format!("{why:?}")))?;
        let letter = message::Letter {
            sender,
            recipients: &recipients,
            subject,
            body,
            files,
            mark: &mark,
            at: now(),
        };
        self.sending()?.send(sender, &recipients, &letter.written())
    }
}

fn refused(why: &str) -> Failure {
    Failure::Refused(why.to_owned())
}

/// The seconds since 1970.
fn now() -> i64 {
    i64::try_from(ide_core::clock::now_ms() / 1000).unwrap_or(i64::MAX)
}

fn folder(arguments: &Value) -> Result<&str, Failure> {
    let folder = arguments.get("folder").and_then(Value::as_str).unwrap_or("INBOX");
    words(folder)
}

/// `text` where it is short and a single line.
fn words(text: &str) -> Result<&str, Failure> {
    if text.is_empty() || text.chars().count() > WORDS || text.chars().any(char::is_control) {
        return Err(refused(
            "words to search for and folders are one line of at most 200 characters",
        ));
    }
    Ok(text)
}

/// The search for what `arguments` name, `now` being the seconds since 1970.
fn criteria(arguments: &Value, now: i64) -> Result<imap::Command, Failure> {
    let of = |name: &str| arguments.get(name).and_then(Value::as_str).map(words).transpose();
    let (from, text) = (of("from")?, of("text")?);
    let is_ascii = [from, text].into_iter().flatten().all(str::is_ascii);
    let mut command = imap::Command::new(if is_ascii {
        "UID SEARCH ALL"
    } else {
        "UID SEARCH CHARSET UTF-8 ALL"
    });
    if arguments.get("unread").and_then(Value::as_bool) == Some(true) {
        command.words(" UNSEEN");
    }
    if let Some(since) = arguments.get("since").filter(|since| !since.is_null()) {
        command.words(&format!(" SINCE {}", day(since, now)?));
    }
    for (key, words) in [("FROM", from), ("TEXT", text)] {
        if let Some(words) = words {
            command.words(&format!(" {key}"));
            command.text(words);
        }
    }
    Ok(command)
}

/// A date or a number of days before `now` as IMAP writes a day, such as `31-Jan-2026`.
fn day(since: &Value, now: i64) -> Result<String, Failure> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let wrong = || refused("`since` is a date such as 2026-01-31 or a number of days up to 36500");
    let date = match since {
        Value::String(day) => DateTime::parse_rfc3339(&format!("{day}T00:00:00")),
        since => (since.as_i64())
            .filter(|days| (0..=36_500).contains(days))
            .map(|days| DateTime::from_timestamp(now - days * 86_400)),
    };
    // The library takes the 30th of February for a day.
    let is_day = |date: &DateTime| DateTime::from_timestamp(date.to_timestamp()).day == date.day;
    let date = (date.filter(DateTime::is_valid).filter(is_day)).ok_or_else(wrong)?;
    let month = MONTHS.get(usize::from(date.month) - 1).ok_or_else(wrong)?;
    Ok(format!("{}-{month}-{:04}", date.day, date.year))
}

impl Peer for Mail<'_> {
    /// Whether both servers let the user in.
    fn ready(&self) -> Result<(), Failure> {
        self.reading()?.end();
        self.sending()?.end();
        Ok(())
    }

    fn tools(&self) -> Result<Vec<Listed>, Failure> {
        Ok(listed())
    }

    fn news(&self, (tool, _): (&Listed, &Trigger), arguments: &Value, since: Option<&Since>) -> Result<News, Failure> {
        if tool.name == SEARCH {
            self.after(arguments, since)
        } else {
            Err(refused("this action does not tell what is new"))
        }
    }

    fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure> {
        let text = match tool.name.as_str() {
            SEARCH => self.search(arguments)?.to_string(),
            READ => self.read(arguments)?.to_string(),
            FOLDERS => self.folders()?.to_string(),
            SEND => {
                self.send(arguments, &[])?;
                TOOK.to_owned()
            }
            _ => return Err(refused("a mailbox has no such action")),
        };
        Ok(said(text))
    }

    fn call_with(&self, tool: &Listed, arguments: &Value, files: &[Enclosed]) -> Result<Outcome, Failure> {
        if files.is_empty() {
            return self.call(tool, arguments);
        }
        if tool.name != SEND {
            return Err(refused("this action takes no files"));
        }
        self.send(arguments, files)?;
        Ok(said(TOOK.to_owned()))
    }
}

fn said(text: String) -> Outcome {
    Outcome {
        parts: vec![Part::Text(text)],
        failed: false,
    }
}

#[cfg(test)]
pub(crate) mod stub;
#[cfg(test)]
mod tests;
