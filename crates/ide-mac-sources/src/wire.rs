//! What the server asks the program that reads the Mac's sources, and what that answers. There is no request that
//! deletes, sends, changes which chats are released, or names a file.

use serde::{Deserialize, Serialize};

/// The most messages, chats, events or reminders one answer holds.
pub const MOST: usize = 200;

/// An app whose chats are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageApp {
    #[serde(rename = "imessage")]
    IMessage,
    #[serde(rename = "whatsapp")]
    WhatsApp,
}

impl MessageApp {
    pub const ALL: [MessageApp; 2] = [MessageApp::IMessage, MessageApp::WhatsApp];

    pub fn source(self) -> Source {
        match self {
            MessageApp::IMessage => Source::IMessage,
            MessageApp::WhatsApp => Source::WhatsApp,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Calendar,
    Reminders,
    /// Only to name whom a number or address belongs to.
    Contacts,
    #[serde(rename = "imessage")]
    IMessage,
    #[serde(rename = "whatsapp")]
    WhatsApp,
    #[serde(other)]
    Unknown,
}

impl Source {
    pub const ALL: [Source; 5] = [
        Source::Calendar,
        Source::Reminders,
        Source::Contacts,
        Source::IMessage,
        Source::WhatsApp,
    ];
}

/// Whether a source can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Open,
    /// macOS has not asked the user yet.
    Unasked,
    /// macOS does not allow it, which the user changes in System Settings.
    Denied,
    /// The app has never kept anything on this Mac.
    Missing,
    /// The app keeps its messages in a way this version does not know.
    Changed,
    #[serde(other)]
    Unknown,
}

/// How many chats of an app the user released; the names stay with the program that keeps the choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    /// Whether every chat is, future ones included, but for `count` exceptions; otherwise only `count` chats are.
    pub all: bool,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceState {
    pub source: Source,
    pub standing: Standing,
    /// For an app with chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<Released>,
}

/// How the sources stand.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub sources: Vec<SourceState>,
    /// Whether the choice of chats can be kept where no other program changes it; without that none is read.
    pub keeps: bool,
}

impl State {
    pub fn of(&self, source: Source) -> Option<&SourceState> {
        self.sources.iter().find(|state| state.source == source)
    }
}

/// Who wants to know, as the server says it; it stands in the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum By {
    Central,
    /// One of the central workspace's own automations; nobody sits there to answer macOS.
    Automation {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Request {
    State {},
    /// Has macOS ask the user for `source`.
    Access {
        source: Source,
    },
    /// Shows the window in which the user chooses the chats.
    Choose {},
    Query {
        by: By,
        query: Query,
    },
    /// What `change` would replace and where it would go, for the question to the user.
    Before {
        change: Change,
    },
    /// Carries out `change`, which the user agreed to over `basis`.
    Carry {
        change: Change,
        basis: Box<Basis>,
    },
}

/// A fixed question. An agent's arguments read as one, so a field it leaves out has a usual value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case", deny_unknown_fields)]
pub enum Query {
    /// The released chats, the latest first, those whose name holds `text`.
    Chats {
        #[serde(default)]
        app: Option<MessageApp>,
        #[serde(default)]
        text: String,
    },
    /// One released chat by its id.
    Chat { app: MessageApp, chat: String },
    /// The latest messages of a chat, or those before the message `before`.
    Messages {
        app: MessageApp,
        chat: String,
        #[serde(default)]
        before: Option<i64>,
        #[serde(default)]
        count: Option<usize>,
    },
    /// The latest messages of the released chats that hold `text`.
    SearchMessages {
        text: String,
        #[serde(default)]
        app: Option<MessageApp>,
        #[serde(default)]
        chat: Option<String>,
        /// In seconds since 1970.
        #[serde(default)]
        since: Option<i64>,
        #[serde(default)]
        count: Option<usize>,
    },
    /// What the calendars hold between two times in seconds since 1970, at most a year apart.
    Events { from: i64, to: i64 },
    Reminders {
        /// Also those done in the last 30 days.
        #[serde(default)]
        done: bool,
    },
    /// Whom a number or mail address belongs to.
    Name { address: String },
}

impl Query {
    /// The sources it reads.
    pub fn sources(&self) -> Vec<Source> {
        let of = |app: Option<MessageApp>| match app {
            Some(app) => vec![app.source()],
            None => MessageApp::ALL.map(MessageApp::source).to_vec(),
        };
        match self {
            Query::Chats { app, .. } | Query::SearchMessages { app, .. } => of(*app),
            Query::Chat { app, .. } | Query::Messages { app, .. } => of(Some(*app)),
            Query::Events { .. } => vec![Source::Calendar],
            Query::Reminders { .. } => vec![Source::Reminders],
            Query::Name { .. } => vec![Source::Contacts],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    pub app: MessageApp,
    /// What the app knows the other side by, which stays over a new installation.
    pub id: String,
    /// The group's title or the name in the user's contacts, else the number or address.
    pub name: String,
    /// What the app calls a person who is not in the contacts; anyone may call themselves so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unverified_name: Option<String>,
    /// The number or mail address of the other side; none for a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub group: bool,
    /// When the last message came, in seconds since 1970; 0 without one.
    pub last: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Counts within its app.
    pub id: i64,
    pub app: MessageApp,
    /// The id and the name of its chat.
    pub chat: String,
    pub chat_name: String,
    /// In seconds since 1970.
    pub at: i64,
    /// Whether the user wrote it.
    pub mine: bool,
    /// Who else did, by the name in the user's contacts, else by number; a name of any other origin says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// None for a picture, a call or whatever else holds no text that can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Messages {
    /// The oldest first.
    pub messages: Vec<Message>,
    /// Whether there may be more than these: earlier ones, or ones the search did not get to.
    pub more: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<Unread>,
}

/// An app with released chats that an answer over several apps leaves out, as it could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    pub app: MessageApp,
    pub why: Refused,
}

/// A calendar or a list of reminders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// What macOS keeps it under, which stays when it is renamed.
    pub id: String,
    pub name: String,
    /// The account it belongs to, as macOS calls it.
    pub account: String,
}

impl Place {
    /// Its name with the account, which tells it from another of that name.
    pub fn label(&self) -> String {
        let name = self.name.trim();
        if self.account.is_empty() {
            name.to_owned()
        } else {
            format!("{name} ({})", self.account)
        }
    }
}

/// What an event says, also of one that does not exist yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventText {
    pub title: String,
    /// In seconds since 1970.
    pub begins: i64,
    pub ends: i64,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub notes: String,
    /// The calendar's name, also with its account in brackets; empty for the one it is in or, if new, the usual one.
    #[serde(default)]
    pub calendar: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Names the one occurrence of an event that repeats.
    pub id: String,
    pub text: EventText,
    #[serde(default)]
    pub kept_in: Place,
    /// Whether others take part, who would hear of a change.
    pub shared: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReminderText {
    pub title: String,
    /// In seconds since 1970.
    #[serde(default)]
    pub due: Option<i64>,
    #[serde(default)]
    pub notes: String,
    /// The list's name, also with its account in brackets; empty for the one it is in or, if new, the usual one.
    #[serde(default)]
    pub list: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub text: ReminderText,
    #[serde(default)]
    pub kept_in: Place,
}

/// An event or a reminder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "thing", rename_all = "snake_case")]
pub enum Thing {
    Event(Event),
    Reminder(Reminder),
}

impl Thing {
    pub fn kept_in(&self) -> &Place {
        match self {
            Thing::Event(event) => &event.kept_in,
            Thing::Reminder(reminder) => &reminder.kept_in,
        }
    }
}

/// What the user is asked about a change over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Basis {
    /// What the change replaces; none for something new.
    pub before: Option<Thing>,
    /// Where it is written, and nowhere else.
    pub place: Place,
}

/// Something to add or change; nothing deletes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    AddEvent {
        event: EventText,
    },
    ChangeEvent {
        id: String,
        /// All of it as it is to be.
        event: EventText,
    },
    AddReminder {
        reminder: ReminderText,
    },
    ChangeReminder {
        id: String,
        reminder: ReminderText,
    },
}

impl Change {
    pub fn source(&self) -> Source {
        match self {
            Change::AddEvent { .. } | Change::ChangeEvent { .. } => Source::Calendar,
            Change::AddReminder { .. } | Change::ChangeReminder { .. } => Source::Reminders,
        }
    }

    /// The id of what it changes; none for something new.
    pub fn id(&self) -> Option<&str> {
        match self {
            Change::ChangeEvent { id, .. } | Change::ChangeReminder { id, .. } => Some(id),
            Change::AddEvent { .. } | Change::AddReminder { .. } => None,
        }
    }

    /// The calendar or list it names; empty where it names none.
    pub fn place(&self) -> &str {
        match self {
            Change::AddEvent { event } | Change::ChangeEvent { event, .. } => event.calendar.trim(),
            Change::AddReminder { reminder } | Change::ChangeReminder { reminder, .. } => reminder.list.trim(),
        }
    }

    /// Whether it makes sense at all.
    pub fn check(&self) -> Result<(), Refused> {
        let (title, in_order) = match self {
            Change::AddEvent { event } | Change::ChangeEvent { event, .. } => {
                (&event.title, event.begins <= event.ends)
            }
            Change::AddReminder { reminder } | Change::ChangeReminder { reminder, .. } => (&reminder.title, true),
        };
        if title.trim().is_empty() || !in_order {
            return Err(Refused::Senseless);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    State(State),
    Chats {
        chats: Vec<Chat>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        unread: Vec<Unread>,
    },
    Messages(Messages),
    Events {
        events: Vec<Event>,
    },
    Reminders {
        reminders: Vec<Reminder>,
    },
    Name {
        name: Option<String>,
    },
    Before(Box<Basis>),
    Done {},
}

/// Why something was not answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refused", rename_all = "snake_case")]
pub enum Refused {
    /// Whoever asked is not the one server launchd runs.
    Caller,
    /// Whoever asked the server may not read this source.
    Role,
    /// The user has not switched the source on for the central workspace's automations.
    Unswitched,
    /// The user has not released the chat, or there is none of that id; which of the two is not said.
    Chat,
    /// The source cannot be read as it stands.
    Standing {
        source: Source,
        standing: Standing,
    },
    /// What a file of `app` lacks that this version looks for.
    Layout {
        app: MessageApp,
        missing: String,
    },
    /// The choice of chats or the key of the log cannot be kept safely.
    NotKept,
    /// The query could not be written into the log, so it was not carried out.
    NotLogged,
    /// The event or reminder is not as the user saw it any more, or is gone.
    Moved,
    /// Several calendars or lists go by the name a change gives, so it needs one of `choices`.
    Ambiguous {
        name: String,
        choices: Vec<String>,
    },
    /// Others take part in the event.
    Shared,
    /// The user said no.
    Declined,
    /// A title or text is missing or too long, or the end lies before the beginning.
    Senseless,
    /// The program is not set up or does not answer.
    Away,
    Failed {
        why: String,
    },
    #[serde(other)]
    Unknown,
}

/// An answer as it crosses the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(Answer),
    Err(Refused),
}

impl From<Result<Answer, Refused>> for Reply {
    fn from(result: Result<Answer, Refused>) -> Reply {
        match result {
            Ok(answer) => Reply::Ok(answer),
            Err(refused) => Reply::Err(refused),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_agents_arguments_read_as_a_query_and_nothing_else_does() {
        let read = |json| serde_json::from_value::<Query>(json);
        assert_eq!(
            read(json!({"query": "messages", "app": "imessage", "chat": "+49"})).unwrap(),
            Query::Messages {
                app: MessageApp::IMessage,
                chat: "+49".into(),
                before: None,
                count: None
            }
        );
        for wrong in [
            json!({"query": "sql", "text": "SELECT 1"}),
            json!({"query": "send", "text": "x"}),
            json!({"query": "delete_event", "id": "x"}),
            json!({"query": "chats", "file": "/etc/passwd"}),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn no_request_deletes_sends_or_chooses_chats() {
        for wrong in ["delete", "send", "release", "choice", "carry_out"] {
            let request = json!({"ask": wrong, "chats": "all"});
            assert!(serde_json::from_value::<Request>(request).is_err(), "{wrong}");
        }
        for wrong in ["delete_event", "delete_reminder", "remove"] {
            let change = json!({"change": wrong, "id": "x"});
            assert!(serde_json::from_value::<Change>(change).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_query_names_what_it_reads() {
        let search = Query::SearchMessages {
            text: "x".into(),
            app: None,
            chat: None,
            since: None,
            count: None,
        };
        assert_eq!(search.sources(), [Source::IMessage, Source::WhatsApp]);
        assert_eq!(Query::Reminders { done: false }.sources(), [Source::Reminders]);
    }

    #[test]
    fn a_change_without_a_title_or_with_its_end_first_is_refused() {
        let event = |title: &str, begins, ends| Change::AddEvent {
            event: EventText {
                title: title.into(),
                begins,
                ends,
                ..EventText::default()
            },
        };
        assert_eq!(event("Zahnarzt", 1, 2).check(), Ok(()));
        assert_eq!(event(" ", 1, 2).check(), Err(Refused::Senseless));
        assert_eq!(event("Zahnarzt", 2, 1).check(), Err(Refused::Senseless));
    }

    #[test]
    fn what_a_newer_program_says_is_still_read() {
        let state: State =
            serde_json::from_value(json!({"sources": [{"source": "photos", "standing": "limited"}], "keeps": true}))
                .unwrap();
        assert_eq!(state.of(Source::Unknown).unwrap().standing, Standing::Unknown);
        let refused: Refused = serde_json::from_value(json!({"refused": "busy"})).unwrap();
        assert_eq!(refused, Refused::Unknown);
    }
}
