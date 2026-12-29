//! Where the reading program answers: each request is checked against the user's choice and written into the log before
//! anything goes out. What the user's own window needs is here too, as methods no request leads to.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ide_core::LockRepairing;
use ide_secrets::SecretStore;

use crate::Helper;
use crate::apple::{Apple, Places};
use crate::choice::Choice;
use crate::log::{Entry, Log};
use crate::messages::{Files, Kept, Store, Wanted};
use crate::people::Book;
use crate::wire::{
    Answer, Basis, By, Change, Chat, MOST, Message, MessageApp, Messages, Place, Query, Refused, Request, Source,
    SourceState, Standing, State, Thing, Unread,
};

/// How many messages come without a number.
const USUAL: usize = 50;
/// How long the names are kept before the contacts are read again.
const NAMES_LAST: Duration = Duration::from_mins(5);
/// The longest time events are asked for, in seconds.
const YEAR: i64 = 366 * 24 * 60 * 60;

pub struct Desk {
    files: Files,
    secrets: Arc<dyn SecretStore>,
    apple: Arc<dyn Apple>,
    log: Log,
    names: Mutex<Option<(Instant, Arc<Book>)>>,
    /// Held over a change from its last check until it is saved.
    writing: Mutex<()>,
    /// Shows the window in which the user chooses.
    show: Box<dyn Fn() + Send + Sync>,
}

impl Desk {
    /// A desk for the messages at `files` that keeps its log in `dir`.
    pub fn new(
        files: Files,
        secrets: Arc<dyn SecretStore>,
        apple: Arc<dyn Apple>,
        dir: &Path,
        show: Box<dyn Fn() + Send + Sync>,
    ) -> Desk {
        Desk {
            files,
            secrets,
            apple,
            log: Log::in_dir(dir),
            names: Mutex::new(None),
            writing: Mutex::new(()),
            show,
        }
    }

    /// The choice as it is kept, for the user's window.
    pub fn choice(&self) -> Result<Choice, Refused> {
        Choice::kept(&*self.secrets)
    }

    pub fn choose(&self, choice: &Choice) -> Result<(), Refused> {
        choice.keep(&*self.secrets)
    }

    /// Every chat of `app`, released or not, for the user's window.
    pub fn every_chat(&self, app: MessageApp) -> Result<Vec<Chat>, Refused> {
        let chats = Store::open(&self.files, app)?.chats(&self.book())?;
        Ok(chats.into_iter().map(|kept| kept.chat).collect())
    }

    /// The latest `most` queries, for the user's window.
    pub fn queries(&self, most: usize) -> Vec<Entry> {
        self.log.latest(most, &*self.secrets)
    }

    fn state(&self) -> State {
        let choice = self.choice();
        let sources = Source::ALL
            .into_iter()
            .map(|source| {
                let app = MessageApp::ALL.into_iter().find(|app| app.source() == source);
                SourceState {
                    source,
                    standing: app.map_or_else(|| self.apple.standing(source), |app| self.files.standing(app)),
                    released: app.and_then(|app| choice.as_ref().ok().map(|choice| choice.of(app).released())),
                }
            })
            .collect();
        State {
            sources,
            keeps: choice.is_ok(),
        }
    }

    /// The names of the user's contacts, none where macOS does not give them; never asks the user.
    fn book(&self) -> Arc<Book> {
        let mut names = self
            .names
            .lock_repairing("the names of the contacts", |names| *names = None);
        if let Some((read, book)) = &*names
            && read.elapsed() < NAMES_LAST
        {
            return book.clone();
        }
        if self.apple.standing(Source::Contacts) != Standing::Open {
            return Arc::default();
        }
        let people = self.apple.people().unwrap_or_else(|why| {
            ide_core::diag::report("reading the contacts", why.told());
            Vec::new()
        });
        let book = Arc::new(Book::of(&people));
        *names = Some((Instant::now(), book.clone()));
        book
    }

    /// Refuses unless macOS lets `source` be read; asks the user first where somebody sits there to answer.
    fn allowed(&self, source: Source, by: &By) -> Result<(), Refused> {
        let standing = match self.apple.standing(source) {
            Standing::Unasked if *by == By::Central => self.apple.request(source),
            standing => standing,
        };
        if standing == Standing::Open {
            Ok(())
        } else {
            Err(Refused::Standing { source, standing })
        }
    }

    fn query(&self, by: &By, query: &Query) -> Result<Answer, Refused> {
        match query {
            Query::Chats { app, text } => self.chats(*app, text),
            Query::Chat { app, chat } => {
                let chat = Released::of(self, *app)?.chat(chat)?.chat.clone();
                Ok(Answer::Chats {
                    chats: vec![chat],
                    unread: Vec::new(),
                })
            }
            Query::Messages {
                app,
                chat,
                before,
                count,
            } => {
                let released = Released::of(self, *app)?;
                let kept = released.chat(chat)?;
                let wanted = released.wanted(&kept.rows, *before, None);
                let (mut messages, more) = released.read(&wanted, counted(*count), "")?;
                messages.reverse();
                Ok(Answer::Messages(Messages {
                    messages,
                    more,
                    unread: Vec::new(),
                }))
            }
            Query::SearchMessages {
                text,
                app,
                chat,
                since,
                count,
            } => self.search(text, *app, chat.as_deref(), *since, counted(*count)),
            Query::Events { from, to } => {
                if to < from || to.saturating_sub(*from) > YEAR {
                    return Err(Refused::Senseless);
                }
                self.allowed(Source::Calendar, by)?;
                let mut events = self.apple.events(*from, *to)?;
                events.truncate(MOST);
                Ok(Answer::Events { events })
            }
            Query::Reminders { done } => {
                self.allowed(Source::Reminders, by)?;
                let mut reminders = self.apple.reminders(*done)?;
                reminders.truncate(MOST);
                Ok(Answer::Reminders { reminders })
            }
            Query::Name { address } => {
                self.allowed(Source::Contacts, by)?;
                let name = self.book().name(address).map(str::to_owned);
                Ok(Answer::Name { name })
            }
        }
    }

    fn chats(&self, app: Option<MessageApp>, text: &str) -> Result<Answer, Refused> {
        let mut chats: Vec<Chat> = Vec::new();
        let (stores, unread) = self.released(app)?;
        if let Some(first) = unread.first().filter(|_| stores.is_empty()) {
            return Err(first.why.clone());
        }
        for released in stores {
            chats.extend(released.chats.into_iter().map(|kept| kept.chat));
        }
        chats.retain(|chat| {
            let others = [&chat.unverified_name, &chat.address];
            holds(&chat.name, text) || others.into_iter().flatten().any(|of| holds(of, text))
        });
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.last));
        chats.truncate(MOST);
        Ok(Answer::Chats { chats, unread })
    }

    fn search(
        &self,
        text: &str,
        app: Option<MessageApp>,
        chat: Option<&str>,
        since: Option<i64>,
        count: usize,
    ) -> Result<Answer, Refused> {
        if text.trim().is_empty() {
            return Err(Refused::Senseless);
        }
        let (mut stores, mut unread) = self.released(app)?;
        if let Some(chat) = chat {
            stores.retain(|released| released.chat(chat).is_ok());
            let choice = self.choice()?;
            unread.retain(|unread| stores.is_empty() && choice.of(unread.app).may_allow(chat));
        }
        if stores.is_empty() {
            match (unread.first(), chat) {
                (Some(first), _) => return Err(first.why.clone()),
                (None, Some(_)) => return Err(Refused::Chat),
                (None, None) => {}
            }
        }
        let mut found: Vec<Message> = Vec::new();
        let mut more = false;
        for released in &stores {
            let rows = match chat {
                Some(chat) => released.chat(chat)?.rows.clone(),
                None => released.rows.clone(),
            };
            let (messages, rest) = released.read(&released.wanted(&rows, None, since), count, text)?;
            found.extend(messages);
            more |= rest;
        }
        found.sort_by_key(|message| std::cmp::Reverse(message.at));
        more |= found.len() > count;
        found.truncate(count);
        found.reverse();
        Ok(Answer::Messages(Messages {
            messages: found,
            more,
            unread,
        }))
    }

    /// The released chats of `app`, or of each app that has some, and which of these apps cannot be read. One that was
    /// never used on this Mac is none of them.
    fn released(&self, app: Option<MessageApp>) -> Result<(Vec<Released>, Vec<Unread>), Refused> {
        if let Some(app) = app {
            return Ok((vec![Released::of(self, app)?], Vec::new()));
        }
        let choice = self.choice()?;
        let mut all = Vec::new();
        let mut unread = Vec::new();
        for app in MessageApp::ALL {
            if choice.of(app).is_empty() {
                continue;
            }
            match Released::of(self, app) {
                Ok(released) => all.push(released),
                Err(Refused::NotKept) => return Err(Refused::NotKept),
                Err(Refused::Standing {
                    standing: Standing::Missing,
                    ..
                }) => {}
                Err(why) => unread.push(Unread { app, why }),
            }
        }
        Ok((all, unread))
    }

    /// What `change` replaces and where it goes, for the question to the user.
    fn basis(&self, change: &Change) -> Result<Basis, Refused> {
        let before = self.before(change)?;
        let named = change.place();
        let stays = (before.as_ref().map(Thing::kept_in))
            .filter(|place| named.is_empty() || named == place.name.trim() || named == place.label());
        let place = match stays {
            Some(place) => place.clone(),
            None => called(self.apple.places(change.source())?, named)?,
        };
        Ok(Basis { before, place })
    }

    fn before(&self, change: &Change) -> Result<Option<Thing>, Refused> {
        change.check()?;
        self.allowed(change.source(), &By::Central)?;
        let Some(id) = change.id() else {
            return Ok(None);
        };
        if change.source() == Source::Reminders {
            return Ok(Some(Thing::Reminder(self.apple.reminder(id)?)));
        }
        let event = self.apple.event(id)?;
        if event.shared {
            return Err(Refused::Shared);
        }
        Ok(Some(Thing::Event(event)))
    }

    /// Whether `change` may be carried out: it still replaces what the user saw and goes where they were told.
    fn unmoved(&self, change: &Change, basis: &Basis) -> Result<(), Refused> {
        let before = self.before(change)?;
        let stays = before.as_ref().is_some_and(|before| *before.kept_in() == basis.place);
        let is_there = stays || self.apple.places(change.source())?.all.contains(&basis.place);
        if before == basis.before && is_there {
            Ok(())
        } else {
            Err(Refused::Moved)
        }
    }

    fn write(&self, change: &Change, Basis { before, place }: &Basis) -> Result<(), Refused> {
        match (change, before) {
            (Change::AddEvent { event }, None) => self.apple.save_event(None, event, place),
            (Change::ChangeEvent { event, .. }, Some(Thing::Event(before))) => {
                self.apple.save_event(Some(before), event, place)
            }
            (Change::AddReminder { reminder }, None) => self.apple.save_reminder(None, reminder, place),
            (Change::ChangeReminder { reminder, .. }, Some(Thing::Reminder(before))) => {
                self.apple.save_reminder(Some(before), reminder, place)
            }
            _ => Err(Refused::Moved),
        }
    }

    /// Writes what `result` answers into the log, and gives it back only once it stands there.
    fn logged(&self, by: &By, what: &str, detail: String, result: Result<Answer, Refused>) -> Result<Answer, Refused> {
        let entry = Entry {
            at: now(),
            by: by.clone(),
            what: what.to_owned(),
            count: result.as_ref().map_or(0, amount),
            refused: result.as_ref().err().cloned(),
            detail,
        };
        self.log.write(&entry, &*self.secrets)?;
        result
    }
}

impl Helper for Desk {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        match request {
            Request::State {} => Ok(Answer::State(self.state())),
            Request::Access { source } => {
                if matches!(source, Source::Calendar | Source::Reminders | Source::Contacts) {
                    self.apple.request(*source);
                }
                Ok(Answer::State(self.state()))
            }
            Request::Choose {} => {
                (self.show)();
                Ok(Answer::Done {})
            }
            Request::Query { by, query } => {
                let (what, detail) = told(query);
                self.logged(by, what, detail, self.query(by, query))
            }
            Request::Before { change } => {
                let basis = self.basis(change).map(|basis| Answer::Before(Box::new(basis)));
                self.logged(&By::Central, "before", title(change), basis)
            }
            Request::Carry { change, basis } => {
                let _turn = self.writing.lock_repairing("the changes of the calendar", |()| {});
                // It is written down first: a change that is made but stands nowhere would be worse than the reverse.
                let ready = self.unmoved(change, basis).map(|()| Answer::Done {});
                self.logged(&By::Central, "change", title(change), ready)?;
                self.write(change, basis).map(|()| Answer::Done {})
            }
        }
    }
}

/// An app's file with the chats of it the user released.
struct Released {
    store: Store,
    chats: Vec<Kept>,
    /// The rows of all of them.
    rows: Vec<i64>,
    book: Arc<Book>,
}

impl Released {
    fn of(desk: &Desk, app: MessageApp) -> Result<Released, Refused> {
        let choice = desk.choice()?;
        let book = desk.book();
        let store = Store::open(&desk.files, app)?;
        let mut chats = store.chats(&book)?;
        chats.retain(|kept| choice.of(app).allows(&kept.chat));
        let rows = chats.iter().flat_map(|kept| kept.rows.iter().copied()).collect();
        Ok(Released {
            store,
            chats,
            rows,
            book,
        })
    }

    fn chat(&self, id: &str) -> Result<&Kept, Refused> {
        self.chats.iter().find(|kept| kept.chat.id == id).ok_or(Refused::Chat)
    }

    fn wanted<'a>(&'a self, rows: &'a [i64], before: Option<i64>, since: Option<i64>) -> Wanted<'a> {
        Wanted {
            rows,
            released: &self.rows,
            before,
            since,
        }
    }

    fn read(&self, wanted: &Wanted, count: usize, text: &str) -> Result<(Vec<Message>, bool), Refused> {
        let named = |row| {
            let kept = self.chats.iter().find(|kept| kept.rows.contains(&row));
            kept.map(|kept| (kept.chat.id.clone(), kept.chat.name.clone()))
                .unwrap_or_default()
        };
        let wanted_text = text.to_lowercase();
        let fits = |said: &str| wanted_text.is_empty() || said.to_lowercase().contains(&wanted_text);
        self.store.messages(wanted, count, fits, named, &self.book)
    }
}

/// The one of `places` that goes by `name`, or the usual one without a name.
fn called(places: Places, name: &str) -> Result<Place, Refused> {
    let failed = |why: String| Refused::Failed { why };
    if name.is_empty() {
        let none = || failed("there is no calendar or list to write to".to_owned());
        return places.usual.ok_or_else(none);
    }
    let mut named = places.all;
    named.retain(|place| place.name.trim() == name || place.label() == name);
    if named.len() > 1 {
        return Err(Refused::Ambiguous {
            name: name.to_owned(),
            choices: named.iter().map(Place::label).collect(),
        });
    }
    let none = || failed(format!("there is no calendar or list {name:?} to write to"));
    named.pop().ok_or_else(none)
}

fn counted(count: Option<usize>) -> usize {
    count.unwrap_or(USUAL).clamp(1, MOST)
}

fn holds(name: &str, text: &str) -> bool {
    name.to_lowercase().contains(&text.trim().to_lowercase())
}

/// The kind of `query` and what of it stands sealed in the log.
fn told(query: &Query) -> (&'static str, String) {
    match query {
        Query::Chats { text, .. } => ("chats", text.clone()),
        Query::Chat { chat, .. } => ("chats", chat.clone()),
        Query::Messages { chat, .. } => ("messages", chat.clone()),
        Query::SearchMessages { text, .. } => ("search_messages", text.clone()),
        Query::Events { .. } => ("events", String::new()),
        Query::Reminders { .. } => ("reminders", String::new()),
        Query::Name { address } => ("name", address.clone()),
    }
}

fn title(change: &Change) -> String {
    match change {
        Change::AddEvent { event } | Change::ChangeEvent { event, .. } => event.title.clone(),
        Change::AddReminder { reminder } | Change::ChangeReminder { reminder, .. } => reminder.title.clone(),
    }
}

fn amount(answer: &Answer) -> usize {
    match answer {
        Answer::Chats { chats, .. } => chats.len(),
        Answer::Messages(messages) => messages.messages.len(),
        Answer::Events { events } => events.len(),
        Answer::Reminders { reminders } => reminders.len(),
        Answer::Name { name } => usize::from(name.is_some()),
        Answer::Before(basis) => usize::from(basis.before.is_some()),
        Answer::State(_) | Answer::Done {} => 0,
    }
}

pub(crate) fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests;
