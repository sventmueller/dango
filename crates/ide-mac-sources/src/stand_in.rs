//! Artificial sources: files laid out like those of Messages and WhatsApp, a calendar in memory and a store for the
//! choice in a file, so the app and its server of a self-test share it.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::{LockRepairing, atomic_write};
use ide_secrets::{SecretError, SecretStore, Turn, Turns};
use rusqlite::{Connection, params};

use crate::apple::{Apple, Places, still};
use crate::body;
use crate::desk::Desk;
use crate::draft::MessageDraft;
pub use crate::messages::Files;
use crate::people::Person;
use crate::wire::{Event, EventText, MessageApp, Place, Refused, Reminder, ReminderText, Source, Standing};

/// A chat to make up: its id as its app writes it, the title and its messages, the oldest first.
pub struct Made<'a> {
    pub id: &'a str,
    pub title: &'a str,
    /// The other sides' addresses.
    pub members: &'a [&'a str],
    pub messages: Vec<Said<'a>>,
}

pub struct Said<'a> {
    /// In seconds since 1970.
    pub at: i64,
    /// The sender's address; none for the user.
    pub from: Option<&'a str>,
    pub text: &'a str,
}

const EPOCH: i64 = 978_307_200;

/// Writes `chats` into a new file at `path` laid out like that of Messages, every second text only as `attributedBody`.
pub fn write_imessage(path: &Path, chats: &[Made]) -> io::Result<()> {
    make(path, |db| {
        db.execute_batch(
            "CREATE TABLE chat (ROWID INTEGER PRIMARY KEY, chat_identifier TEXT, service_name TEXT, display_name TEXT);
             CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT, service TEXT);
             CREATE TABLE message (ROWID INTEGER PRIMARY KEY, guid TEXT, text TEXT, attributedBody BLOB, handle_id INTEGER,
                service TEXT, date INTEGER, is_from_me INTEGER, item_type INTEGER DEFAULT 0,
                associated_message_type INTEGER DEFAULT 0);
             CREATE TABLE chat_handle_join (chat_id INTEGER, handle_id INTEGER);
             CREATE TABLE chat_message_join (chat_id INTEGER, message_id INTEGER, message_date INTEGER);",
        )?;
        let mut handles: HashMap<&str, i64> = HashMap::new();
        for chat in chats {
            db.execute(
                "INSERT INTO chat (chat_identifier, service_name, display_name) VALUES (?1, 'iMessage', ?2)",
                params![chat.id, chat.title],
            )?;
            let row = db.last_insert_rowid();
            for &member in chat.members {
                let handle = if let Some(&handle) = handles.get(member) {
                    handle
                } else {
                    db.execute("INSERT INTO handle (id, service) VALUES (?1, 'iMessage')", [member])?;
                    let handle = db.last_insert_rowid();
                    handles.insert(member, handle);
                    handle
                };
                db.execute("INSERT INTO chat_handle_join VALUES (?1, ?2)", [row, handle])?;
            }
            for (number, said) in chat.messages.iter().enumerate() {
                let archived = number % 2 == 1;
                let date = (said.at - EPOCH) * 1_000_000_000;
                db.execute(
                    "INSERT INTO message (text, attributedBody, handle_id, service, date, is_from_me)
                     VALUES (?1, ?2, ?3, 'iMessage', ?4, ?5)",
                    params![
                        (!archived).then_some(said.text),
                        archived.then(|| body::archive(said.text)),
                        said.from
                            .and_then(|from| handles.get(from))
                            .copied()
                            .unwrap_or_default(),
                        date,
                        said.from.is_none(),
                    ],
                )?;
                let message = db.last_insert_rowid();
                db.execute(
                    "INSERT INTO chat_message_join VALUES (?1, ?2, ?3)",
                    [row, message, date],
                )?;
            }
        }
        Ok(())
    })
}

/// Writes `chats` into a new file at `path` laid out like that of WhatsApp.
pub fn write_whatsapp(path: &Path, chats: &[Made]) -> io::Result<()> {
    make(path, |db| {
        db.execute_batch(
            "CREATE TABLE ZWACHATSESSION (Z_PK INTEGER PRIMARY KEY, ZCONTACTJID TEXT, ZPARTNERNAME TEXT);
             CREATE TABLE ZWAGROUPMEMBER (Z_PK INTEGER PRIMARY KEY, ZMEMBERJID TEXT, ZCONTACTNAME TEXT, ZCHATSESSION INTEGER);
             CREATE TABLE ZWAMESSAGE (Z_PK INTEGER PRIMARY KEY, ZTEXT TEXT, ZISFROMME INTEGER, ZFROMJID TEXT, ZTOJID TEXT,
                ZPUSHNAME TEXT, ZCHATSESSION INTEGER, ZGROUPMEMBER INTEGER, ZMESSAGEDATE TIMESTAMP);",
        )?;
        for chat in chats {
            db.execute(
                "INSERT INTO ZWACHATSESSION (ZCONTACTJID, ZPARTNERNAME) VALUES (?1, ?2)",
                [chat.id, chat.title],
            )?;
            let row = db.last_insert_rowid();
            for said in &chat.messages {
                let mut member = None;
                if let Some(from) = said.from.filter(|_| chat.id.ends_with("@g.us")) {
                    db.execute(
                        "INSERT INTO ZWAGROUPMEMBER (ZMEMBERJID, ZCHATSESSION) VALUES (?1, ?2)",
                        params![from, row],
                    )?;
                    member = Some(db.last_insert_rowid());
                }
                let date = i32::try_from(said.at - EPOCH).map(f64::from).unwrap_or_default() + 0.25;
                db.execute(
                    "INSERT INTO ZWAMESSAGE (ZTEXT, ZISFROMME, ZFROMJID, ZCHATSESSION, ZGROUPMEMBER, ZMESSAGEDATE)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        said.text,
                        said.from.is_none(),
                        said.from.map(|_| chat.id),
                        row,
                        member,
                        date
                    ],
                )?;
            }
        }
        Ok(())
    })
}

fn make(path: &Path, fill: impl FnOnce(&Connection) -> rusqlite::Result<()>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Another process of the self-test finds the whole file or none.
    let new = path.with_extension("new");
    Connection::open(&new)
        .and_then(|db| {
            db.execute_batch("PRAGMA journal_mode=WAL; BEGIN;")?;
            fill(&db)?;
            db.execute_batch("COMMIT;")
        })
        .map_err(io::Error::other)?;
    std::fs::rename(new, path)
}

/// What happens between the last look at a calendar and a change of it.
pub type Meanwhile = Arc<dyn Fn(&StandInApple) + Send + Sync>;

/// A calendar, reminders and contacts in memory.
#[derive(Default)]
pub struct Calendar {
    pub events: Vec<Event>,
    pub reminders: Vec<Reminder>,
    pub people: Vec<Person>,
    /// What macOS allows; a source that is not here has not been asked for.
    pub standing: HashMap<&'static str, Standing>,
    /// What macOS answers when it is asked.
    pub answers: Option<Standing>,
    /// The sources macOS asked the user for.
    pub asked: Vec<Source>,
    /// Where events and reminders are kept; a source that is not here has the one of [`usual`].
    pub places: HashMap<&'static str, Places>,
    pub meanwhile: Option<Meanwhile>,
}

/// The one calendar or list there is where none are made up.
pub fn usual(source: Source) -> Place {
    Place {
        id: format!("usual {}", key(source)),
        name: "Privat".into(),
        account: "iCloud".into(),
    }
}

#[derive(Default)]
pub struct StandInApple(Mutex<Calendar>);

impl StandInApple {
    pub fn holding(calendar: Calendar) -> StandInApple {
        StandInApple(Mutex::new(calendar))
    }

    pub fn lock(&self) -> MutexGuard<'_, Calendar> {
        self.0.lock_repairing("the artificial calendar", |_| {})
    }

    fn happens_meanwhile(&self) {
        let meanwhile = self.lock().meanwhile.clone();
        if let Some(meanwhile) = meanwhile {
            meanwhile(self);
        }
    }
}

/// The name `standing` goes by in [`Calendar::standing`].
pub fn key(source: Source) -> &'static str {
    match source {
        Source::Calendar => "calendar",
        Source::Reminders => "reminders",
        Source::Contacts => "contacts",
        Source::IMessage | Source::WhatsApp | Source::Unknown => "other",
    }
}

impl Apple for StandInApple {
    fn standing(&self, source: Source) -> Standing {
        self.lock()
            .standing
            .get(key(source))
            .copied()
            .unwrap_or(Standing::Unasked)
    }

    fn request(&self, source: Source) -> Standing {
        let mut calendar = self.lock();
        calendar.asked.push(source);
        let answer = calendar.answers.unwrap_or(Standing::Denied);
        *calendar.standing.entry(key(source)).or_insert(answer)
    }

    fn events(&self, from: i64, to: i64) -> Result<Vec<Event>, Refused> {
        let calendar = self.lock();
        let within = |event: &&Event| event.text.begins < to && event.text.ends >= from;
        Ok(calendar.events.iter().filter(within).cloned().collect())
    }

    fn reminders(&self, done: bool) -> Result<Vec<Reminder>, Refused> {
        let calendar = self.lock();
        let wanted = |reminder: &&Reminder| done || !reminder.text.done;
        Ok(calendar.reminders.iter().filter(wanted).cloned().collect())
    }

    fn event(&self, id: &str) -> Result<Event, Refused> {
        let calendar = self.lock();
        calendar
            .events
            .iter()
            .find(|event| event.id == id)
            .cloned()
            .ok_or(Refused::Moved)
    }

    fn reminder(&self, id: &str) -> Result<Reminder, Refused> {
        let calendar = self.lock();
        calendar
            .reminders
            .iter()
            .find(|reminder| reminder.id == id)
            .cloned()
            .ok_or(Refused::Moved)
    }

    fn places(&self, source: Source) -> Result<Places, Refused> {
        let kept = self.lock().places.get(key(source)).cloned();
        Ok(kept.unwrap_or_else(|| Places {
            usual: Some(usual(source)),
            all: vec![usual(source)],
        }))
    }

    fn save_event(&self, approved: Option<&Event>, event: &EventText, place: &Place) -> Result<(), Refused> {
        self.happens_meanwhile();
        if let Some(approved) = approved {
            still(&self.event(&approved.id)?, approved)?;
        }
        let mut calendar = self.lock();
        let new = Event {
            id: approved.map_or_else(|| format!("event {}", calendar.events.len()), |event| event.id.clone()),
            text: EventText {
                calendar: place.name.clone(),
                ..event.clone()
            },
            kept_in: place.clone(),
            shared: false,
        };
        calendar.events.retain(|event| event.id != new.id);
        calendar.events.push(new);
        Ok(())
    }

    fn save_reminder(
        &self,
        approved: Option<&Reminder>,
        reminder: &ReminderText,
        place: &Place,
    ) -> Result<(), Refused> {
        self.happens_meanwhile();
        if let Some(approved) = approved
            && self.reminder(&approved.id)? != *approved
        {
            return Err(Refused::Moved);
        }
        let mut calendar = self.lock();
        let number = calendar.reminders.len();
        let new = Reminder {
            id: approved.map_or_else(|| format!("reminder {number}"), |reminder| reminder.id.clone()),
            text: ReminderText {
                list: place.name.clone(),
                ..reminder.clone()
            },
            kept_in: place.clone(),
        };
        calendar.reminders.retain(|reminder| reminder.id != new.id);
        calendar.reminders.push(new);
        Ok(())
    }

    fn people(&self) -> Result<Vec<Person>, Refused> {
        Ok(self.lock().people.clone())
    }
}

/// Secrets in a file, which protects nothing.
pub struct FileStore {
    file: PathBuf,
    turns: Turns,
}

impl FileStore {
    pub fn at(file: PathBuf) -> FileStore {
        FileStore {
            file,
            turns: Turns::default(),
        }
    }

    fn read(&self) -> Result<HashMap<String, String>, SecretError> {
        let kept = atomic_write::read_json(&self.file).map_err(|error| SecretError::other(error.to_string()))?;
        Ok(kept.unwrap_or_default())
    }

    fn change(&self, change: impl FnOnce(&mut HashMap<String, String>)) -> Result<(), SecretError> {
        let mut kept = self.read()?;
        change(&mut kept);
        atomic_write::write_json(&self.file, &kept).map_err(|error| SecretError::other(error.to_string()))
    }
}

impl SecretStore for FileStore {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.read()?.remove(account))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.change(|kept| {
            kept.insert(account.to_owned(), secret.to_owned());
        })
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.change(|kept| {
            kept.remove(account);
        })
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }
}

/// The artificial sources of a self-test below `dir`, made on the first call.
pub fn desk(dir: &Path, show: Box<dyn Fn() + Send + Sync>) -> io::Result<Desk> {
    let files = Files {
        imessage: dir.join("chat.db"),
        whatsapp: dir.join("ChatStorage.sqlite"),
    };
    if !files.whatsapp.exists() {
        write_imessage(&files.imessage, &imessages())?;
        write_whatsapp(&files.whatsapp, &whatsapps())?;
    }
    let calendar = Calendar {
        people: vec![
            person("Anna Berger", "+49 170 1234567"),
            person("Dr. Weiß", "praxis@example.com"),
            person("Bernd Krause", "+49 170 9998877"),
            person("Therapie Dr. Lang", "+49 171 1112233"),
        ],
        standing: HashMap::from([
            (key(Source::Calendar), Standing::Open),
            (key(Source::Contacts), Standing::Open),
        ]),
        ..Calendar::default()
    };
    Ok(Desk::new(
        files,
        Arc::new(FileStore::at(dir.join("choice.json"))),
        Arc::new(StandInApple::holding(calendar)),
        dir,
        show,
    ))
}

/// A reply to one of the artificial chats of WhatsApp.
pub fn draft() -> MessageDraft {
    MessageDraft {
        id: "draft-1".into(),
        app: MessageApp::WhatsApp,
        to: "Bernd Krause".into(),
        address: Some("491719876543".into()),
        text: "Hallo Bernd, Donnerstag um 18 Uhr passt mir gut. Soll ich etwas mitbringen?".into(),
    }
}

fn person(name: &str, address: &str) -> Person {
    Person {
        name: name.into(),
        addresses: vec![address.into()],
    }
}

/// 14 September 2026, 9:00 UTC.
const DAY: i64 = 1_789_376_400;

fn imessages() -> Vec<Made<'static>> {
    vec![
        Made {
            id: "+491701234567",
            title: "",
            members: &["+491701234567"],
            messages: vec![
                Said {
                    at: DAY,
                    from: Some("+491701234567"),
                    text: "Kommst du morgen zum Abendessen?",
                },
                Said {
                    at: DAY + 600,
                    from: None,
                    text: "Gern, wann?",
                },
            ],
        },
        Made {
            id: "praxis@example.com",
            title: "",
            members: &["praxis@example.com"],
            messages: vec![Said {
                at: DAY + 60,
                from: Some("praxis@example.com"),
                text: "Ihr Befund liegt vor.",
            }],
        },
    ]
}

fn whatsapps() -> Vec<Made<'static>> {
    let said = |at, text| Said {
        at: DAY + at,
        from: Some("491719876543@s.whatsapp.net"),
        text,
    };
    let one = |id, title, message| Made {
        id,
        title,
        members: &[],
        messages: vec![message],
    };
    vec![
        one("491709998877@s.whatsapp.net", "Bernd Krause", said(300, "Danke dir!")),
        one(
            "120363000000000001@g.us",
            "Familie",
            said(900, "Wer bringt den Kuchen mit?"),
        ),
        one(
            "120363000000000002@g.us",
            "Hausgemeinschaft",
            said(1200, "Der Aufzug geht wieder."),
        ),
        one(
            "491711112233@s.whatsapp.net",
            "Therapie Dr. Lang",
            said(1500, "Bis Donnerstag."),
        ),
        one(
            "120363000000000003@g.us",
            "Tennis am Dienstag",
            said(1800, "Halle 2 ist gebucht."),
        ),
    ]
}
