use std::path::PathBuf;

use ide_core::testing::{Scratch, scratch};
use ide_secrets::Memory;
use rusqlite::Connection;

use super::*;
use crate::apple::Places;
use crate::choice::{Known, Reach};
use crate::people::Person;
use crate::stand_in::{Calendar, Made, Said, StandInApple, key, usual, write_imessage, write_whatsapp};
use crate::wire::{Event, EventText, Reminder, ReminderText};

const NOON: i64 = 1_800_000_000;
const ANNA: &str = "+491701234567";
const DOCTOR: &str = "+491709999999";
const FAMILY: &str = "120363000000000001@g.us";

struct Setting {
    dir: Scratch,
    desk: Desk,
    apple: Arc<StandInApple>,
    secrets: Arc<Memory>,
    files: Files,
}

fn said<'a>(at: i64, from: Option<&'a str>, text: &'a str) -> Said<'a> {
    Said {
        at: NOON + at,
        from,
        text,
    }
}

fn setting(calendar: Calendar) -> Setting {
    let dir = scratch("mac-sources-desk");
    let files = Files {
        imessage: dir.path().join("a?b#c%/chat.db"),
        whatsapp: dir.path().join("wa/ChatStorage.sqlite"),
    };
    let imessages = [
        Made {
            id: ANNA,
            title: "",
            members: &[ANNA],
            messages: vec![
                said(0, Some(ANNA), "Kommst du?"),
                said(60, None, "Ja, gern. Größe M"),
                said(120, Some(ANNA), "Bring Kuchen mit"),
            ],
        },
        Made {
            id: DOCTOR,
            title: "",
            members: &[DOCTOR],
            messages: vec![said(30, Some(DOCTOR), "Der Befund: Kuchen meiden")],
        },
    ];
    let whatsapps = [
        Made {
            id: FAMILY,
            title: "Familie",
            members: &[],
            messages: vec![said(90, Some("491701234567@s.whatsapp.net"), "Kuchen ist da")],
        },
        Made {
            id: "status@broadcast",
            title: "Status",
            members: &[],
            messages: vec![said(95, Some("491701234567@s.whatsapp.net"), "Kuchen im Status")],
        },
    ];
    write_imessage(&files.imessage, &imessages).unwrap();
    write_whatsapp(&files.whatsapp, &whatsapps).unwrap();
    let apple = Arc::new(StandInApple::holding(calendar));
    let secrets = Arc::new(Memory::default());
    let log = dir.path().join("log");
    std::fs::create_dir(&log).unwrap();
    let desk = Desk::new(files.clone(), secrets.clone(), apple.clone(), &log, Box::new(|| {}));
    Setting {
        dir,
        desk,
        apple,
        secrets,
        files,
    }
}

fn contacts() -> Calendar {
    let person = |name: &str, address: &str| Person {
        name: name.into(),
        addresses: vec![address.into()],
    };
    Calendar {
        people: vec![person("Anna", "0170 1234567"), person("Dr. Weiß", "0170 9999999")],
        standing: [(key(Source::Contacts), Standing::Open)].into(),
        ..Calendar::default()
    }
}

fn known(id: &str, name: &str) -> Known {
    Known {
        id: id.into(),
        name: name.into(),
    }
}

impl Setting {
    fn release(&self, imessage: Reach, whatsapp: Reach) {
        self.desk.choose(&Choice { imessage, whatsapp }).unwrap();
    }

    fn ask(&self, query: Query) -> Result<Answer, Refused> {
        self.desk.ask(&Request::Query { by: By::Central, query })
    }

    fn basis(&self, change: &Change) -> Result<Basis, Refused> {
        match self.desk.ask(&Request::Before { change: change.clone() })? {
            Answer::Before(basis) => Ok(*basis),
            other => panic!("{other:?}"),
        }
    }

    /// Carries `change` out as the user who agrees to it at once.
    fn carry(&self, change: &Change) -> Result<Answer, Refused> {
        let basis = self.basis(change)?;
        self.desk.ask(&Request::Carry {
            change: change.clone(),
            basis: Box::new(basis),
        })
    }

    fn search(&self, text: &str) -> Vec<String> {
        texts(self.found(text, None))
    }

    fn found(&self, text: &str, chat: Option<&str>) -> Result<Answer, Refused> {
        let query = Query::SearchMessages {
            text: text.into(),
            app: None,
            chat: chat.map(str::to_owned),
            since: None,
            count: None,
        };
        self.ask(query)
    }

    fn read(&self, app: MessageApp, chat: &str, before: Option<i64>, count: usize) -> Result<Answer, Refused> {
        self.ask(Query::Messages {
            app,
            chat: chat.into(),
            before,
            count: Some(count),
        })
    }

    fn chats(&self) -> Vec<String> {
        let query = Query::Chats {
            app: None,
            text: String::new(),
        };
        match self.ask(query).unwrap() {
            Answer::Chats { chats, .. } => chats.into_iter().map(|chat| chat.name).collect(),
            other => panic!("{other:?}"),
        }
    }
}

fn messages(answer: Result<Answer, Refused>) -> Messages {
    match answer.unwrap() {
        Answer::Messages(messages) => messages,
        other => panic!("{other:?}"),
    }
}

fn texts(answer: Result<Answer, Refused>) -> Vec<String> {
    let messages = messages(answer).messages;
    messages.into_iter().filter_map(|message| message.text).collect()
}

fn all_but(except: Vec<Known>) -> Reach {
    Reach::All {
        except,
        allowed: Vec::new(),
    }
}

fn everything() -> Reach {
    all_but(Vec::new())
}

#[test]
fn before_the_user_chose_nothing_is_read() {
    let setting = setting(contacts());
    assert!(setting.chats().is_empty());
    assert!(setting.search("Kuchen").is_empty());
    assert_eq!(setting.read(MessageApp::IMessage, ANNA, None, 5), Err(Refused::Chat));
}

#[test]
fn an_excepted_chat_is_read_by_no_query() {
    let setting = setting(contacts());
    let except = vec![known(DOCTOR, "Dr. Weiß")];
    setting.release(all_but(except), everything());
    assert_eq!(setting.chats(), ["Anna", "Familie"]);
    assert_eq!(setting.search("kuchen"), ["Kuchen ist da", "Bring Kuchen mit"]);
    assert!(setting.search("Befund").is_empty());
    assert_eq!(setting.read(MessageApp::IMessage, DOCTOR, None, 5), Err(Refused::Chat));
    let there = Query::SearchMessages {
        text: "Befund".into(),
        app: None,
        chat: Some(DOCTOR.into()),
        since: None,
        count: None,
    };
    assert_eq!(setting.ask(there), Err(Refused::Chat));
}

#[test]
fn a_message_that_also_lies_in_an_excepted_chat_stays_out() {
    let setting = setting(contacts());
    let db = Connection::open(&setting.files.imessage).unwrap();
    db.execute_batch("INSERT INTO chat_message_join SELECT 1, ROWID, date FROM message WHERE handle_id = 2")
        .unwrap();
    let except = vec![known(DOCTOR, "Dr. Weiß")];
    setting.release(all_but(except), Reach::Nothing);
    assert!(setting.search("Befund").is_empty());
    assert_eq!(texts(setting.read(MessageApp::IMessage, ANNA, None, 10)).len(), 3);
}

#[test]
fn a_chat_is_found_by_its_id_unless_it_is_excepted() {
    let setting = setting(contacts());
    let except = vec![known(DOCTOR, "Dr. Weiß")];
    setting.release(all_but(except), Reach::Nothing);
    let one = |chat: &str| {
        setting.ask(Query::Chat {
            app: MessageApp::IMessage,
            chat: chat.into(),
        })
    };
    let Ok(Answer::Chats { chats, .. }) = one(ANNA) else {
        panic!()
    };
    assert_eq!(chats.first().unwrap().address.as_deref(), Some(ANNA));
    assert_eq!(one(DOCTOR), Err(Refused::Chat));
}

#[test]
fn a_chosen_chat_is_all_there_is() {
    let setting = setting(contacts());
    let chats = vec![known(FAMILY, "Familie")];
    setting.release(Reach::Nothing, Reach::Only { chats });
    assert_eq!(setting.chats(), ["Familie"]);
    assert_eq!(setting.search("Kuchen"), ["Kuchen ist da"]);
}

#[test]
fn a_changed_choice_holds_for_the_next_query() {
    let setting = setting(contacts());
    setting.release(everything(), Reach::Nothing);
    assert_eq!(setting.search("Befund").len(), 1);
    setting.release(Reach::Nothing, Reach::Nothing);
    assert!(setting.search("Befund").is_empty());
}

#[test]
fn a_chat_is_read_in_pages_with_names_and_archived_texts() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let latest = messages(setting.read(MessageApp::IMessage, ANNA, None, 2));
    assert!(latest.more);
    let said: Vec<_> = latest
        .messages
        .iter()
        .map(|message| message.text.as_deref().unwrap())
        .collect();
    assert_eq!(said, ["Ja, gern. Größe M", "Bring Kuchen mit"]);
    let [first, last] = latest.messages.as_slice() else {
        panic!("{latest:?}")
    };
    assert!(first.mine && first.from.is_none() && first.at == NOON + 60);
    assert_eq!(last.from.as_deref(), Some("Anna"));
    let earlier = messages(setting.read(MessageApp::IMessage, ANNA, Some(first.id), 2));
    assert!(!earlier.more);
    assert_eq!(earlier.messages.first().unwrap().text.as_deref(), Some("Kommst du?"));
    let family = messages(setting.read(MessageApp::WhatsApp, FAMILY, None, 2));
    let first = family.messages.first().unwrap();
    assert_eq!((first.at, first.from.as_deref()), (NOON + 90, Some("Anna")));
}

#[test]
fn reactions_are_no_messages() {
    let setting = setting(contacts());
    setting.release(everything(), Reach::Nothing);
    let db = Connection::open(&setting.files.imessage).unwrap();
    db.execute("UPDATE message SET associated_message_type = 2000 WHERE ROWID = 1", [])
        .unwrap();
    assert!(setting.search("Kommst").is_empty());
}

#[test]
fn an_app_that_writes_meanwhile_is_read_and_not_disturbed() {
    let setting = setting(contacts());
    setting.release(everything(), Reach::Nothing);
    let mut app = Connection::open(&setting.files.imessage).unwrap();
    app.execute("UPDATE message SET text = 'Kuchen, neu' WHERE ROWID = 1", [])
        .unwrap();
    let writing = app.transaction().unwrap();
    writing
        .execute("UPDATE message SET text = 'Kuchen, ungesagt' WHERE ROWID = 1", [])
        .unwrap();
    assert!(setting.search("Kuchen").contains(&"Kuchen, neu".to_owned()));
    writing.commit().unwrap();
    assert!(setting.search("Kuchen").contains(&"Kuchen, ungesagt".to_owned()));
}

#[test]
fn reading_changes_no_file_of_an_app() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let kept = |file: &PathBuf| {
        let beside = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
        (std::fs::read(file).unwrap(), beside)
    };
    let before = [&setting.files.imessage, &setting.files.whatsapp].map(kept);
    setting.search("Kuchen");
    assert_eq!([&setting.files.imessage, &setting.files.whatsapp].map(kept), before);
}

#[test]
fn a_file_laid_out_otherwise_is_not_read_and_says_what_is_missing() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let db = Connection::open(&setting.files.whatsapp).unwrap();
    db.execute_batch("ALTER TABLE ZWAMESSAGE RENAME COLUMN ZTEXT TO ZBODY")
        .unwrap();
    drop(db);
    let refused = Refused::Layout {
        app: MessageApp::WhatsApp,
        missing: "ZWAMESSAGE.ZTEXT".into(),
    };
    assert!(refused.told().contains("ZWAMESSAGE.ZTEXT"));
    assert_eq!(setting.read(MessageApp::WhatsApp, FAMILY, None, 5), Err(refused));
    let Ok(Answer::State(state)) = setting.desk.ask(&Request::State {}) else {
        panic!()
    };
    assert_eq!(state.of(Source::WhatsApp).unwrap().standing, Standing::Changed);
    assert_eq!(state.of(Source::IMessage).unwrap().standing, Standing::Open);
    assert_eq!(setting.search("Bring"), ["Bring Kuchen mit"]);
}

fn break_whatsapp(setting: &Setting) -> Refused {
    let db = Connection::open(&setting.files.whatsapp).unwrap();
    db.execute_batch("ALTER TABLE ZWAMESSAGE RENAME COLUMN ZTEXT TO ZBODY")
        .unwrap();
    Refused::Layout {
        app: MessageApp::WhatsApp,
        missing: "ZWAMESSAGE.ZTEXT".into(),
    }
}

#[test]
fn an_answer_over_both_apps_names_the_one_that_could_not_be_read() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let why = break_whatsapp(&setting);
    let app = MessageApp::WhatsApp;
    let unread = vec![Unread { app, why: why.clone() }];
    assert_eq!(messages(setting.found("Kuchen", None)).unread, unread);
    let every = Query::Chats {
        app: None,
        text: String::new(),
    };
    let named = |setting: &Setting| match setting.ask(every.clone()) {
        Ok(Answer::Chats { unread, .. }) => unread,
        other => panic!("{other:?}"),
    };
    assert_eq!(named(&setting), unread);
    // Its chats are not said to be kept back, and those of the other app are read without a warning.
    assert_eq!(setting.found("Kuchen", Some(FAMILY)), Err(why.clone()));
    assert!(messages(setting.found("Kuchen", Some(ANNA))).unread.is_empty());
    let except = vec![known(FAMILY, "Familie")];
    setting.release(everything(), all_but(except));
    assert_eq!(setting.found("Kuchen", Some(FAMILY)), Err(Refused::Chat));

    setting.release(Reach::Nothing, everything());
    assert_eq!(setting.found("Kuchen", None), Err(why));
    setting.release(everything(), Reach::Nothing);
    assert!(named(&setting).is_empty(), "nothing of it is released");
    setting.release(everything(), everything());
    std::fs::remove_file(&setting.files.whatsapp).unwrap();
    assert!(named(&setting).is_empty(), "it was never used");
}

#[test]
fn an_app_that_was_never_used_or_is_closed_off_is_told_apart() {
    use std::os::unix::fs::PermissionsExt;
    let setting = setting(contacts());
    setting.release(everything(), everything());
    std::fs::remove_file(&setting.files.whatsapp).unwrap();
    std::fs::set_permissions(&setting.files.imessage, std::fs::Permissions::from_mode(0o000)).unwrap();
    let standing = |app| setting.files.standing(app);
    assert_eq!(standing(MessageApp::WhatsApp), Standing::Missing);
    assert_eq!(standing(MessageApp::IMessage), Standing::Denied);
}

#[test]
fn every_query_stands_in_the_log_also_a_refused_one() {
    let setting = setting(contacts());
    setting.release(everything(), Reach::Nothing);
    setting.search("Kuchen");
    assert!(setting.read(MessageApp::IMessage, "+490", None, 1).is_err());
    let log = setting.desk.queries(10);
    let [refused, search] = log.as_slice() else {
        panic!("{log:?}")
    };
    assert_eq!(
        (search.what.as_str(), search.detail.as_str(), search.count),
        ("search_messages", "Kuchen", 2)
    );
    assert_eq!((refused.refused.as_ref(), refused.count), (Some(&Refused::Chat), 0));
}

#[test]
fn without_the_log_nothing_goes_out_and_nothing_is_changed() {
    let mut calendar = contacts();
    calendar.standing.insert(key(Source::Calendar), Standing::Open);
    let setting = setting(calendar);
    setting.release(everything(), everything());
    let log = setting.dir.path().join("log");
    std::fs::remove_dir(&log).unwrap();
    std::fs::write(&log, "").unwrap();
    assert_eq!(
        setting.read(MessageApp::IMessage, ANNA, None, 1),
        Err(Refused::NotLogged)
    );
    let change = Change::AddEvent { event: dentist() };
    let carry = Request::Carry {
        change,
        basis: Box::default(),
    };
    assert_eq!(setting.desk.ask(&carry), Err(Refused::NotLogged));
    assert!(setting.apple.lock().events.is_empty());
}

#[test]
fn a_damaged_choice_releases_nothing() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    setting.secrets.set("mac-sources.chats", "{}").unwrap();
    assert_eq!(setting.read(MessageApp::IMessage, ANNA, None, 1), Err(Refused::NotKept));
    let Ok(Answer::State(state)) = setting.desk.ask(&Request::State {}) else {
        panic!()
    };
    assert!(!state.keeps);
}

fn dentist() -> EventText {
    EventText {
        title: "Zahnarzt".into(),
        begins: NOON,
        ends: NOON + 3600,
        ..EventText::default()
    }
}

fn event(id: &str, shared: bool) -> Event {
    Event {
        id: id.into(),
        text: dentist(),
        kept_in: Place::default(),
        shared,
    }
}

fn events_of(by: By) -> Request {
    let query = Query::Events {
        from: NOON - 60,
        to: NOON + 60,
    };
    Request::Query { by, query }
}

#[test]
fn macos_is_asked_when_the_central_workspace_first_looks_and_never_for_an_automation() {
    let setting = setting(Calendar {
        events: vec![event("a", false)],
        answers: Some(Standing::Open),
        ..Calendar::default()
    });
    let morning = By::Automation { name: "Morgen".into() };
    let unasked = Refused::Standing {
        source: Source::Calendar,
        standing: Standing::Unasked,
    };
    assert_eq!(setting.desk.ask(&events_of(morning.clone())), Err(unasked));
    assert!(setting.apple.lock().asked.is_empty());
    assert!(setting.desk.ask(&events_of(By::Central)).is_ok());
    assert_eq!(setting.apple.lock().asked, [Source::Calendar]);
    let events = vec![event("a", false)];
    assert_eq!(setting.desk.ask(&events_of(morning)), Ok(Answer::Events { events }));
}

#[test]
fn without_the_leave_of_macos_the_answer_names_what_is_missing() {
    let setting = setting(Calendar::default());
    let Err(refused) = setting.desk.ask(&events_of(By::Central)) else {
        panic!()
    };
    assert!(refused.told().contains("calendar") && refused.told().contains("settings"));
    let reminders = Request::Query {
        by: By::Central,
        query: Query::Reminders { done: false },
    };
    let Err(refused) = setting.desk.ask(&reminders) else {
        panic!()
    };
    assert!(refused.told().contains("reminders"));
}

#[test]
fn a_change_replaces_only_what_the_user_saw() {
    let setting = setting(Calendar {
        events: vec![event("a", false), event("theirs", true)],
        answers: Some(Standing::Open),
        ..Calendar::default()
    });
    let later = EventText {
        ends: NOON + 7200,
        ..dentist()
    };
    let change = |id: &str| Change::ChangeEvent {
        id: id.into(),
        event: later.clone(),
    };
    let basis = setting.basis(&change("a")).unwrap();
    assert_eq!(basis.before, Some(Thing::Event(event("a", false))));
    let carry = |basis: Basis| Request::Carry {
        change: change("a"),
        basis: Box::new(basis),
    };
    assert_eq!(setting.desk.ask(&carry(Basis::default())), Err(Refused::Moved));
    setting.desk.ask(&carry(basis.clone())).unwrap();
    assert_eq!(setting.apple.lock().events.last().unwrap().text, later);
    assert_eq!(setting.desk.ask(&carry(basis)), Err(Refused::Moved));
    let shared = setting.desk.ask(&Request::Before {
        change: change("theirs"),
    });
    assert_eq!(shared, Err(Refused::Shared));
    let gone = setting.desk.ask(&Request::Before { change: change("gone") });
    assert_eq!(gone, Err(Refused::Moved));
}

#[test]
fn a_reminder_is_added_and_ticked_off() {
    let setting = setting(Calendar {
        answers: Some(Standing::Open),
        ..Calendar::default()
    });
    let reminder = ReminderText {
        title: "Kuchen kaufen".into(),
        ..ReminderText::default()
    };
    let add = Change::AddReminder {
        reminder: reminder.clone(),
    };
    setting.carry(&add).unwrap();
    let id = setting.apple.lock().reminders.first().unwrap().id.clone();
    let done = Change::ChangeReminder {
        id,
        reminder: ReminderText { done: true, ..reminder },
    };
    setting.carry(&done).unwrap();
    assert!(setting.apple.lock().reminders.first().unwrap().text.done);
}

#[test]
fn the_window_shows_every_chat_and_a_request_only_opens_it() {
    let shown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut setting = setting(contacts());
    let seen = shown.clone();
    setting.desk.show = Box::new(move || seen.store(true, std::sync::atomic::Ordering::Relaxed));
    let every = setting.desk.every_chat(MessageApp::IMessage).unwrap();
    assert_eq!(every.len(), 2);
    assert_eq!(setting.desk.ask(&Request::Choose {}), Ok(Answer::Done {}));
    assert!(shown.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(setting.desk.choice(), Ok(Choice::default()));
}

#[test]
fn whom_a_number_belongs_to() {
    let setting = setting(contacts());
    let name = Query::Name { address: ANNA.into() };
    assert_eq!(
        setting.ask(name),
        Ok(Answer::Name {
            name: Some("Anna".into())
        })
    );
}

#[test]
fn who_is_not_in_the_contacts_goes_by_number_and_not_by_a_name_they_chose() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let db = Connection::open(&setting.files.whatsapp).unwrap();
    db.execute_batch(
        "INSERT INTO ZWACHATSESSION VALUES (10, '491605550000@s.whatsapp.net', 'Anna');
         INSERT INTO ZWACHATSESSION VALUES (11, '77@lid', 'Anna');
         INSERT INTO ZWAMESSAGE (ZTEXT, ZISFROMME, ZFROMJID, ZCHATSESSION, ZMESSAGEDATE)
              VALUES ('Direkt', 0, '491605550000@s.whatsapp.net', 10, 1), ('Ohne Nummer', 0, '77@lid', 11, 1);
         INSERT INTO ZWAGROUPMEMBER VALUES (20, '491605550000@s.whatsapp.net', 'Anna', 1);
         INSERT INTO ZWAMESSAGE (ZTEXT, ZISFROMME, ZCHATSESSION, ZGROUPMEMBER, ZMESSAGEDATE)
              VALUES ('In der Gruppe', 0, 1, 20, 1);",
    )
    .unwrap();
    let from = |text: &str| messages(setting.found(text, None)).messages.remove(0).from.unwrap();
    assert_eq!(from("Direkt"), "+491605550000");
    assert_eq!(from("In der Gruppe"), "+491605550000");
    assert_eq!(from("Ohne Nummer"), "unverified: Anna");
    let to = |id: &str| {
        let answer = setting.ask(Query::Chat {
            app: MessageApp::WhatsApp,
            chat: id.into(),
        });
        let Ok(Answer::Chats { chats, .. }) = answer else {
            panic!("{answer:?}")
        };
        let chat = chats.first().unwrap();
        assert_eq!(chat.unverified_name.as_deref(), Some("Anna"));
        crate::draft::MessageDraft::to(chat, "d".into(), "Ja".into()).to
    };
    assert_eq!(to("491605550000@s.whatsapp.net"), "+491605550000");
    assert_eq!(to("77@lid"), "~Anna");
}

#[test]
fn a_time_beyond_every_calendar_breaks_no_query() {
    let setting = setting(contacts());
    setting.release(everything(), everything());
    let imessage = Connection::open(&setting.files.imessage).unwrap();
    imessage
        .execute("UPDATE message SET date = ?1 WHERE ROWID = 1", [i64::MIN])
        .unwrap();
    let whatsapp = Connection::open(&setting.files.whatsapp).unwrap();
    whatsapp
        .execute("UPDATE ZWAMESSAGE SET ZMESSAGEDATE = 1e300", [])
        .unwrap();
    assert_eq!(setting.chats().len(), 3);
    for since in [i64::MIN, i64::MAX] {
        for app in MessageApp::ALL {
            let query = Query::SearchMessages {
                text: "k".into(),
                app: Some(app),
                chat: None,
                since: Some(since),
                count: None,
            };
            assert!(setting.ask(query).is_ok(), "{app:?} since {since}");
        }
    }
}

#[test]
fn a_page_begins_only_at_a_message_of_its_own_chat() {
    let setting = setting(contacts());
    let except = vec![known(DOCTOR, "Dr. Weiß")];
    setting.release(all_but(except), everything());
    let before = |app, chat: &str, id| messages(setting.read(app, chat, Some(id), 10));
    // 4 is the doctor's, 2 one of the status posts; both are later than a message of the chat that is read.
    for (app, chat, foreign) in [(MessageApp::IMessage, ANNA, 4), (MessageApp::WhatsApp, FAMILY, 2)] {
        assert_eq!(before(app, chat, foreign), Messages::default(), "{app:?}");
        assert_eq!(before(app, chat, 999), Messages::default(), "{app:?}");
    }
    assert_eq!(before(MessageApp::IMessage, ANNA, 3).messages.len(), 2);
}

fn place(id: &str, name: &str, account: &str) -> Place {
    Place {
        id: id.into(),
        name: name.into(),
        account: account.into(),
    }
}

fn add_to(calendar: &str) -> Change {
    Change::AddEvent {
        event: EventText {
            calendar: calendar.into(),
            ..dentist()
        },
    }
}

/// Two calendars of the same name, the second of which is the usual one.
fn two_families() -> Setting {
    let all = vec![place("own", "Familie", "iCloud"), place("theirs", "Familie", "Google")];
    let places = Places {
        usual: all.last().cloned(),
        all,
    };
    setting(Calendar {
        answers: Some(Standing::Open),
        places: [(key(Source::Calendar), places)].into(),
        ..Calendar::default()
    })
}

#[test]
fn an_ambiguous_calendar_is_refused_with_the_choices_and_one_of_them_is_taken() {
    let setting = two_families();
    let refused = setting.basis(&add_to("Familie")).unwrap_err();
    let told = refused.told();
    assert!(
        told.contains("Familie (iCloud)") && told.contains("Familie (Google)"),
        "{told}"
    );
    assert_eq!(setting.basis(&add_to("Familie (iCloud)")).unwrap().place.id, "own");
    assert_eq!(setting.basis(&add_to("")).unwrap().place.id, "theirs");
    assert!(setting.basis(&add_to("Arbeit")).is_err());
}

#[test]
fn an_event_goes_to_the_calendar_of_the_card_although_another_became_the_usual_one() {
    let setting = two_families();
    let basis = setting.basis(&add_to("")).unwrap();
    let carry = Request::Carry {
        change: add_to(""),
        basis: Box::new(basis),
    };
    let turn_to = |all: Vec<Place>| {
        let places = Places {
            usual: all.first().cloned(),
            all,
        };
        setting.apple.lock().places.insert(key(Source::Calendar), places);
    };
    turn_to(vec![
        place("own", "Familie", "iCloud"),
        place("theirs", "Familie", "Google"),
    ]);
    setting.desk.ask(&carry).unwrap();
    assert_eq!(setting.apple.lock().events.first().unwrap().kept_in.id, "theirs");
    turn_to(vec![
        place("own", "Familie", "iCloud"),
        place("new", "Familie", "Google"),
    ]);
    assert_eq!(setting.desk.ask(&carry), Err(Refused::Moved));
}

#[test]
fn a_change_that_names_no_calendar_stays_in_its_own() {
    let setting = two_families();
    setting.carry(&add_to("Familie (iCloud)")).unwrap();
    let id = setting.apple.lock().events.first().unwrap().id.clone();
    for calendar in ["", "Familie"] {
        let event = EventText {
            calendar: calendar.into(),
            ..dentist()
        };
        let change = Change::ChangeEvent { id: id.clone(), event };
        assert_eq!(setting.basis(&change).unwrap().place.id, "own");
    }
}

#[test]
fn what_changes_right_before_the_saving_is_not_written_over() {
    let change = Change::ChangeEvent {
        id: "a".into(),
        event: EventText {
            title: "Zahnarzt, neu".into(),
            ..dentist()
        },
    };
    let mut noted = event("a", false);
    noted.text.notes = "Karte mitbringen".into();
    for (now, refused) in [(noted, Refused::Moved), (event("a", true), Refused::Shared)] {
        let elsewhere = now.clone();
        let setting = setting(Calendar {
            events: vec![event("a", false)],
            answers: Some(Standing::Open),
            meanwhile: Some(Arc::new(move |apple| apple.lock().events = vec![elsewhere.clone()])),
            ..Calendar::default()
        });
        assert_eq!(setting.carry(&change), Err(refused));
        assert_eq!(setting.apple.lock().events, [now]);
    }
}

#[test]
fn a_reminder_that_changes_right_before_the_saving_is_not_written_over() {
    let reminder = |title: &str| Reminder {
        id: "r".into(),
        text: ReminderText {
            title: title.into(),
            ..ReminderText::default()
        },
        kept_in: usual(Source::Reminders),
    };
    let setting = setting(Calendar {
        reminders: vec![reminder("Milch")],
        answers: Some(Standing::Open),
        meanwhile: Some(Arc::new(move |apple| apple.lock().reminders = vec![reminder("Brot")])),
        ..Calendar::default()
    });
    let change = Change::ChangeReminder {
        id: "r".into(),
        reminder: ReminderText {
            title: "Milch, zwei".into(),
            ..ReminderText::default()
        },
    };
    assert_eq!(setting.carry(&change), Err(Refused::Moved));
}

#[test]
fn one_change_is_saved_at_a_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (saving, most) = (AtomicUsize::new(0), Arc::new(AtomicUsize::new(0)));
    let seen = most.clone();
    let setting = setting(Calendar {
        answers: Some(Standing::Open),
        meanwhile: Some(Arc::new(move |_| {
            seen.fetch_max(saving.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            saving.fetch_sub(1, Ordering::SeqCst);
        })),
        ..Calendar::default()
    });
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| setting.carry(&add_to("")).unwrap());
        }
    });
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert_eq!(setting.apple.lock().events.len(), 3);
}
