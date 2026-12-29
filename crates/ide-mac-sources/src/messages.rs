//! Chats and messages out of the files of Messages and WhatsApp. Both apps go on writing while they are read, so a file
//! is opened for reading alone and each query sees one moment of it.

mod imessage;
mod whatsapp;

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::layout::{self, failed};
use crate::people::Book;
use crate::wire::{Chat, Message, MessageApp, Refused, Standing};

/// The longest text of a message that goes out, in characters.
const LONGEST: usize = 4000;
/// The most messages one search looks through.
const SCANNED: usize = 50_000;
/// How long to wait for the app to be done with its file.
const PATIENCE: Duration = Duration::from_secs(3);
/// Seconds from 1970 to 2001, where both apps begin to count.
const EPOCH: i64 = 978_307_200;

/// Where the two apps keep their messages.
#[derive(Debug, Clone)]
pub struct Files {
    pub imessage: PathBuf,
    pub whatsapp: PathBuf,
}

impl Files {
    pub fn of_home(home: &Path) -> Files {
        Files {
            imessage: home.join("Library/Messages/chat.db"),
            whatsapp: home.join("Library/Group Containers/group.net.whatsapp.WhatsApp.shared/ChatStorage.sqlite"),
        }
    }

    fn of(&self, app: MessageApp) -> &Path {
        match app {
            MessageApp::IMessage => &self.imessage,
            MessageApp::WhatsApp => &self.whatsapp,
        }
    }

    /// Whether the messages of `app` can be read.
    pub fn standing(&self, app: MessageApp) -> Standing {
        match Store::open(self, app) {
            Ok(_) => Standing::Open,
            Err(Refused::Standing { standing, .. }) => standing,
            Err(Refused::Layout { .. }) => Standing::Changed,
            Err(_) => Standing::Unknown,
        }
    }
}

/// A chat with the rows its app keeps it under; iMessage has one per service for the same person.
#[derive(Debug, Clone)]
pub struct Kept {
    pub chat: Chat,
    pub rows: Vec<i64>,
}

/// Which messages are wanted.
pub struct Wanted<'a> {
    /// The rows of the chats to read from.
    pub rows: &'a [i64],
    /// The rows of every released chat. A message that also lies in another chat stays out.
    pub released: &'a [i64],
    pub before: Option<i64>,
    /// In seconds since 1970.
    pub since: Option<i64>,
}

/// A message as its app keeps it.
struct Row {
    id: i64,
    chat: i64,
    /// In seconds since 2001.
    at: i64,
    mine: bool,
    address: Option<String>,
    /// What the app calls the sender, who may have chosen it.
    name: Option<String>,
    text: Option<String>,
}

/// The open file of an app, as it is at one moment.
pub struct Store {
    app: MessageApp,
    db: Connection,
}

impl Store {
    pub fn open(files: &Files, app: MessageApp) -> Result<Store, Refused> {
        let path = files.of(app);
        let standing = |standing| Refused::Standing {
            source: app.source(),
            standing,
        };
        let journaled = match journaled(path) {
            Ok(journaled) => journaled,
            Err(error) => {
                return Err(match error.kind() {
                    ErrorKind::NotFound => standing(Standing::Missing),
                    ErrorKind::PermissionDenied => standing(Standing::Denied),
                    _ => Refused::Failed { why: error.to_string() },
                });
            }
        };
        // An app that ended in good order leaves no journal, and SQLite cannot read a file of this kind without one
        // unless it is told that nobody writes.
        let mut journal = path.as_os_str().to_owned();
        journal.push("-wal");
        let how = if journaled && !Path::new(&journal).exists() {
            "immutable=1"
        } else {
            "readonly_shm=1"
        };
        let db = connect(path, how).map_err(|error| failed(&error))?;
        layout::check(&db, app)?;
        Ok(Store { app, db })
    }

    /// Every chat of the app, a person with the name out of `book` or with their number, the latest first.
    pub fn chats(&self, book: &Book) -> Result<Vec<Kept>, Refused> {
        let chats = match self.app {
            MessageApp::IMessage => imessage::chats(&self.db, book),
            MessageApp::WhatsApp => whatsapp::chats(&self.db, book),
        };
        let mut chats = chats?;
        chats.sort_by(|a, b| b.chat.last.cmp(&a.chat.last).then_with(|| a.chat.id.cmp(&b.chat.id)));
        Ok(chats)
    }

    /// Up to `count` of the `wanted` messages that `fits`, the latest first, and whether there may be more.
    pub fn messages(
        &self,
        wanted: &Wanted,
        count: usize,
        fits: impl Fn(&str) -> bool,
        named: impl Fn(i64) -> (String, String),
        book: &Book,
    ) -> Result<(Vec<Message>, bool), Refused> {
        let mut found = Vec::new();
        let mut looked = 0;
        let mut more = false;
        let visit = |row: Row| {
            looked += 1;
            let text = row.text.as_deref().and_then(readable);
            if fits(text.as_deref().unwrap_or_default()) {
                if found.len() == count {
                    more = true;
                    return ControlFlow::Break(());
                }
                let (chat, chat_name) = named(row.chat);
                let known = row.address.as_deref().and_then(|address| book.name(address));
                found.push(Message {
                    id: row.id,
                    app: self.app,
                    chat,
                    chat_name,
                    at: row.at.saturating_add(EPOCH),
                    mine: row.mine,
                    from: (!row.mine)
                        .then(|| {
                            let unverified = || row.name.map(|name| format!("unverified: {name}"));
                            known.map(str::to_owned).or(row.address).or_else(unverified)
                        })
                        .flatten(),
                    text,
                });
            }
            ControlFlow::Continue(())
        };
        match self.app {
            MessageApp::IMessage => imessage::visit(&self.db, wanted, visit)?,
            MessageApp::WhatsApp => whatsapp::visit(&self.db, wanted, visit)?,
        }
        Ok((found, more || looked == SCANNED))
    }
}

/// Whether the file keeps a journal beside it, as its header says; an error where it cannot be read at all.
fn journaled(path: &Path) -> std::io::Result<bool> {
    let mut header = [0; 20];
    File::open(path)?.read_exact(&mut header)?;
    let [.., version] = header;
    Ok(version == 2)
}

fn connect(path: &Path, how: &str) -> rusqlite::Result<Connection> {
    let mut address = String::from("file:");
    for part in path.to_string_lossy().chars() {
        match part {
            '%' => address.push_str("%25"),
            '?' => address.push_str("%3f"),
            '#' => address.push_str("%23"),
            other => address.push(other),
        }
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(format!("{address}?mode=ro&{how}"), flags)?;
    db.busy_timeout(PATIENCE)?;
    // Views and triggers of a file somebody else wrote call no functions, and nothing is put down on the disk.
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; BEGIN;")?;
    Ok(db)
}

/// `text` without the marks of attachments, cut to what one message may take; none where nothing is left.
fn readable(text: &str) -> Option<String> {
    let text = text.replace('\u{fffc}', "");
    let text = text.trim();
    match text.char_indices().nth(LONGEST) {
        _ if text.is_empty() => None,
        Some((end, _)) => Some(format!("{}…", text.get(..end)?)),
        None => Some(text.to_owned()),
    }
}

fn as_json(rows: &[i64]) -> String {
    serde_json::json!(rows).to_string()
}

/// `text` unless it is empty.
fn filled(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.trim().is_empty())
}
