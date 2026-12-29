//! Calendar, reminders and contacts over EventKit and Contacts. Each call opens a store of its own, as neither
//! framework says its objects may change threads, and a store that lives on would show a calendar as it was.

use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use ide_mac_sources::apple::{Apple, Places, still};
use ide_mac_sources::people::Person;
use ide_mac_sources::wire::{Event, EventText, Place, Refused, Reminder, ReminderText, Source, Standing};
use ide_ui_common::util::guarded;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2_contacts::{
    CNAuthorizationStatus, CNContact, CNContactEmailAddressesKey, CNContactFamilyNameKey, CNContactFetchRequest,
    CNContactGivenNameKey, CNContactNicknameKey, CNContactOrganizationNameKey, CNContactPhoneNumbersKey,
    CNContactStore, CNEntityType, CNKeyDescriptor,
};
use objc2_event_kit::{EKAuthorizationStatus, EKCalendar, EKEntityType, EKEvent, EKEventStore, EKReminder, EKSpan};
use objc2_foundation::{NSArray, NSCalendar, NSCalendarUnit, NSDate, NSError, NSString};

/// How long the user may take to answer macOS.
const ANSWER: Duration = Duration::from_secs(100);
const FETCH: Duration = Duration::from_secs(20);
const MONTH: f64 = 30.0 * 24.0 * 60.0 * 60.0;

/// Apple's own frameworks.
pub struct Frameworks;

impl Apple for Frameworks {
    fn standing(&self, source: Source) -> Standing {
        let of_events = |kind| {
            // SAFETY: A class method without conditions.
            match unsafe { EKEventStore::authorizationStatusForEntityType(kind) } {
                EKAuthorizationStatus::FullAccess => Standing::Open,
                EKAuthorizationStatus::NotDetermined => Standing::Unasked,
                _ => Standing::Denied,
            }
        };
        match source {
            Source::Calendar => of_events(EKEntityType::Event),
            Source::Reminders => of_events(EKEntityType::Reminder),
            Source::Contacts => {
                // SAFETY: A class method without conditions.
                match unsafe { CNContactStore::authorizationStatusForEntityType(CNEntityType::Contacts) } {
                    CNAuthorizationStatus::Authorized => Standing::Open,
                    CNAuthorizationStatus::NotDetermined => Standing::Unasked,
                    _ => Standing::Denied,
                }
            }
            Source::IMessage | Source::WhatsApp | Source::Unknown => Standing::Unknown,
        }
    }

    fn request(&self, source: Source) -> Standing {
        let (answered, answer) = mpsc::channel();
        let done = RcBlock::new(move |_: Bool, _: *mut NSError| {
            guarded((), || {
                // Whoever asked may have given up.
                let _ = answered.send(());
            });
        });
        match source {
            // SAFETY: The block lives until the answer came or the wait is over, and EventKit copies it.
            Source::Calendar => unsafe {
                store().requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&done));
            },
            // SAFETY: As above.
            Source::Reminders => unsafe {
                store().requestFullAccessToRemindersWithCompletion(RcBlock::as_ptr(&done));
            },
            // SAFETY: Contacts copies the block.
            Source::Contacts => unsafe {
                CNContactStore::new().requestAccessForEntityType_completionHandler(CNEntityType::Contacts, &done);
            },
            Source::IMessage | Source::WhatsApp | Source::Unknown => return Standing::Unknown,
        }
        if let Err(why) = answer.recv_timeout(ANSWER) {
            ide_core::diag::report("waiting for the user's answer to macOS", why);
        }
        self.standing(source)
    }

    fn events(&self, from: i64, to: i64) -> Result<Vec<Event>, Refused> {
        let store = store();
        let mut events: Vec<Event> = found(&store, from, to).iter().map(|event| event_of(&event)).collect();
        events.sort_by_key(|event| event.text.begins);
        Ok(events)
    }

    fn reminders(&self, done: bool) -> Result<Vec<Reminder>, Refused> {
        let store = store();
        // SAFETY: Predicates of the store for the store; nil stands for no limit and every list.
        let mut wanted = vec![unsafe {
            store.predicateForIncompleteRemindersWithDueDateStarting_ending_calendars(None, None, None)
        }];
        if done {
            let since = NSDate::dateWithTimeIntervalSinceNow(-MONTH);
            // SAFETY: As above.
            wanted.push(unsafe {
                store.predicateForCompletedRemindersWithCompletionDateStarting_ending_calendars(
                    Some(&since),
                    None,
                    None,
                )
            });
        }
        let mut reminders = Vec::new();
        for predicate in wanted {
            let (sent, received) = mpsc::channel();
            let take = RcBlock::new(move |fetched: *mut NSArray<EKReminder>| {
                guarded((), || {
                    // SAFETY: EventKit hands over an array or nil for the length of the call.
                    let fetched = unsafe { fetched.as_ref() };
                    let fetched =
                        fetched.map(|all| all.iter().map(|reminder| reminder_of(&reminder)).collect::<Vec<_>>());
                    drop(sent.send(fetched));
                });
            });
            // SAFETY: A predicate of this store; EventKit copies the block.
            unsafe { store.fetchRemindersMatchingPredicate_completion(&predicate, &take) };
            let fetched = received.recv_timeout(FETCH).map_err(|why| failed(&why.to_string()))?;
            reminders.extend(fetched.ok_or_else(|| failed("Reminders did not answer"))?);
        }
        reminders.sort_by_key(|reminder| reminder.text.due.unwrap_or(i64::MAX));
        Ok(reminders)
    }

    fn event(&self, id: &str) -> Result<Event, Refused> {
        let store = store();
        Ok(event_of(&*find(&store, id)?))
    }

    fn reminder(&self, id: &str) -> Result<Reminder, Refused> {
        let store = store();
        Ok(reminder_of(&*find_reminder(&store, id)?))
    }

    fn places(&self, source: Source) -> Result<Places, Refused> {
        let store = store();
        // SAFETY: Getters of the store and of its calendars.
        unsafe {
            let (kind, usual) = if source == Source::Reminders {
                (EKEntityType::Reminder, store.defaultCalendarForNewReminders())
            } else {
                (EKEntityType::Event, store.defaultCalendarForNewEvents())
            };
            let all = store.calendarsForEntityType(kind);
            let written = all.iter().filter(|calendar| calendar.allowsContentModifications());
            Ok(Places {
                usual: usual.map(|usual| place_of(&usual)),
                all: written.map(|calendar| place_of(&calendar)).collect(),
            })
        }
    }

    fn save_event(&self, approved: Option<&Event>, text: &EventText, place: &Place) -> Result<(), Refused> {
        let store = store();
        let (event, before) = if let Some(approved) = approved {
            let event = find(&store, &approved.id)?;
            let now = event_of(&event);
            still(&now, approved)?;
            (event, now)
        } else {
            let nothing = Event {
                id: String::new(),
                text: EventText::default(),
                kept_in: Place::default(),
                shared: false,
            };
            // SAFETY: A new event of this store.
            (unsafe { EKEvent::eventWithEventStore(&store) }, nothing)
        };
        let (is_new, kept_in, before) = (approved.is_none(), before.kept_in, before.text);
        // Only what differs is written, as a place set as text loses its map and its travel time.
        // SAFETY: Setters of an event of this store with values EventKit copies.
        unsafe {
            if is_new || text.title != before.title {
                event.setTitle(Some(&NSString::from_str(&text.title)));
            }
            if is_new || text.all_day != before.all_day {
                event.setAllDay(text.all_day);
            }
            if is_new || (text.begins, text.ends) != (before.begins, before.ends) {
                event.setStartDate(Some(&date(text.begins)));
                event.setEndDate(Some(&date(text.ends)));
            }
            if text.place != before.place {
                event.setLocation(filled(&text.place).as_deref());
            }
            if text.notes != before.notes {
                event.setNotes(filled(&text.notes).as_deref());
            }
            if place.id != kept_in.id {
                event.setCalendar(Some(&*calendar(&store, place)?));
            }
            store.saveEvent_span_commit_error(&event, EKSpan::ThisEvent, true)
        }
        .map_err(|error| failed(&error.localizedDescription().to_string()))
    }

    fn save_reminder(&self, approved: Option<&Reminder>, text: &ReminderText, place: &Place) -> Result<(), Refused> {
        let store = store();
        let (reminder, before, kept_in) = if let Some(approved) = approved {
            let reminder = find_reminder(&store, &approved.id)?;
            let now = reminder_of(&reminder);
            if now != *approved {
                return Err(Refused::Moved);
            }
            (reminder, now.text, now.kept_in)
        } else {
            // SAFETY: A new reminder of this store.
            let reminder = unsafe { EKReminder::reminderWithEventStore(&store) };
            (reminder, ReminderText::default(), Place::default())
        };
        // SAFETY: Setters of a reminder of this store with values EventKit copies.
        unsafe {
            if text.title != before.title {
                reminder.setTitle(Some(&NSString::from_str(&text.title)));
            }
            // A date without a time would become midnight if it were written back unchanged.
            if text.due != before.due {
                let units = NSCalendarUnit::Year
                    | NSCalendarUnit::Month
                    | NSCalendarUnit::Day
                    | NSCalendarUnit::Hour
                    | NSCalendarUnit::Minute;
                let due = text
                    .due
                    .map(|due| NSCalendar::currentCalendar().components_fromDate(units, &date(due)));
                reminder.setDueDateComponents(due.as_deref());
            }
            if text.notes != before.notes {
                reminder.setNotes(filled(&text.notes).as_deref());
            }
            if text.done != before.done {
                reminder.setCompleted(text.done);
            }
            if place.id != kept_in.id {
                reminder.setCalendar(Some(&*calendar(&store, place)?));
            }
            store.saveReminder_commit_error(&reminder, true)
        }
        .map_err(|error| failed(&error.localizedDescription().to_string()))
    }

    fn people(&self) -> Result<Vec<Person>, Refused> {
        // SAFETY: Constants of the framework.
        let keys = unsafe {
            [
                CNContactGivenNameKey,
                CNContactFamilyNameKey,
                CNContactNicknameKey,
                CNContactOrganizationNameKey,
                CNContactPhoneNumbersKey,
                CNContactEmailAddressesKey,
            ]
        };
        let keys: Vec<&ProtocolObject<dyn CNKeyDescriptor>> = keys.into_iter().map(ProtocolObject::from_ref).collect();
        // SAFETY: The initializer of a request with keys of the framework.
        let request = unsafe {
            CNContactFetchRequest::initWithKeysToFetch(CNContactFetchRequest::alloc(), &NSArray::from_slice(&keys))
        };
        let (sent, received) = mpsc::channel();
        let each = RcBlock::new(move |contact: NonNull<CNContact>, _: NonNull<Bool>| {
            guarded((), || {
                // SAFETY: Contacts hands over a contact for the length of the call.
                drop(sent.send(person(unsafe { contact.as_ref() })));
            });
        });
        let mut error = None;
        // SAFETY: The block runs only during the call.
        let read = unsafe {
            CNContactStore::new().enumerateContactsWithFetchRequest_error_usingBlock(&request, Some(&mut error), &each)
        };
        drop(each);
        if read {
            Ok(received.iter().collect())
        } else {
            let why = error.map(|error| error.localizedDescription().to_string());
            Err(failed(&why.unwrap_or_default()))
        }
    }
}

fn failed(why: &str) -> Refused {
    Refused::Failed { why: why.to_owned() }
}

fn store() -> Retained<EKEventStore> {
    // SAFETY: NSObject's `new`.
    unsafe { EKEventStore::new() }
}

/// The events that touch the time between `from` and `to`.
fn found(store: &EKEventStore, from: i64, to: i64) -> Retained<NSArray<EKEvent>> {
    // SAFETY: A predicate of the store for the store; nil stands for every calendar.
    unsafe {
        let within = store.predicateForEventsWithStartDate_endDate_calendars(&date(from), &date(to), None);
        store.eventsMatchingPredicate(&within)
    }
}

/// The occurrence `id` names: the event's identifier, an at sign and when it begins, for EventKit finds a repeating
/// event by its identifier only at its first time.
fn find(store: &EKEventStore, id: &str) -> Result<Retained<EKEvent>, Refused> {
    let (_, begins) = id.rsplit_once('@').ok_or(Refused::Moved)?;
    let begins: i64 = begins.parse().map_err(|_| Refused::Moved)?;
    let day = found(store, begins.saturating_sub(1), begins.saturating_add(1));
    day.iter().find(|event| id_of(event) == id).ok_or(Refused::Moved)
}

fn find_reminder(store: &EKEventStore, id: &str) -> Result<Retained<EKReminder>, Refused> {
    // SAFETY: A lookup by a string; what is found may be an event.
    let item = unsafe { store.calendarItemWithIdentifier(&NSString::from_str(id)) };
    item.and_then(|item| item.downcast::<EKReminder>().ok())
        .ok_or(Refused::Moved)
}

fn id_of(event: &EKEvent) -> String {
    // SAFETY: Getters of an event whose store lives.
    let (id, begins) = unsafe { (event.eventIdentifier(), event.startDate()) };
    format!(
        "{}@{}",
        id.map(|id| id.to_string()).unwrap_or_default(),
        seconds(&begins)
    )
}

fn event_of(event: &EKEvent) -> Event {
    // SAFETY: Getters of an event whose store lives.
    unsafe {
        let kept_in = event.calendar().map(|calendar| place_of(&calendar)).unwrap_or_default();
        Event {
            id: id_of(event),
            text: EventText {
                title: event.title().to_string(),
                begins: seconds(&event.startDate()),
                ends: seconds(&event.endDate()),
                all_day: event.isAllDay(),
                place: said(event.location()),
                notes: said(event.notes()),
                calendar: kept_in.name.clone(),
            },
            kept_in,
            shared: event.hasAttendees(),
        }
    }
}

fn reminder_of(reminder: &EKReminder) -> Reminder {
    // SAFETY: Getters of a reminder whose store lives.
    unsafe {
        let due = reminder.dueDateComponents();
        let due = due.and_then(|due| NSCalendar::currentCalendar().dateFromComponents(&due));
        let kept_in = reminder.calendar().map(|list| place_of(&list)).unwrap_or_default();
        Reminder {
            id: reminder.calendarItemIdentifier().to_string(),
            text: ReminderText {
                title: reminder.title().to_string(),
                due: due.map(|due| seconds(&due)),
                notes: said(reminder.notes()),
                list: kept_in.name.clone(),
                done: reminder.isCompleted(),
            },
            kept_in,
        }
    }
}

fn place_of(calendar: &EKCalendar) -> Place {
    // SAFETY: Getters of a calendar whose store lives.
    unsafe {
        Place {
            id: calendar.calendarIdentifier().to_string(),
            name: calendar.title().to_string(),
            account: calendar
                .source()
                .map(|account| account.title().to_string())
                .unwrap_or_default(),
        }
    }
}

/// The calendar or list with the id of `place`, whatever others go by its name.
fn calendar(store: &EKEventStore, place: &Place) -> Result<Retained<EKCalendar>, Refused> {
    // SAFETY: A lookup by a string.
    unsafe { store.calendarWithIdentifier(&NSString::from_str(&place.id)) }.ok_or(Refused::Moved)
}

fn person(contact: &CNContact) -> Person {
    // SAFETY: Getters of a contact fetched with the keys they need.
    unsafe {
        let (given, family) = (contact.givenName().to_string(), contact.familyName().to_string());
        let whole = format!("{given} {family}");
        let others = [contact.nickname().to_string(), contact.organizationName().to_string()];
        let name = std::iter::once(whole.trim().to_owned())
            .chain(others)
            .find(|name| !name.is_empty());
        let numbers = contact.phoneNumbers();
        let numbers = numbers.iter().map(|number| number.value().stringValue().to_string());
        let mails = contact.emailAddresses();
        let mails = mails.iter().map(|mail| mail.value().to_string());
        Person {
            name: name.unwrap_or_default(),
            addresses: numbers.chain(mails).collect(),
        }
    }
}

fn said(text: Option<Retained<NSString>>) -> String {
    text.map(|text| text.to_string()).unwrap_or_default()
}

fn filled(text: &str) -> Option<Retained<NSString>> {
    (!text.is_empty()).then(|| NSString::from_str(text))
}

#[expect(clippy::cast_precision_loss, reason = "seconds stay exact for millions of years")]
fn date(seconds: i64) -> Retained<NSDate> {
    NSDate::dateWithTimeIntervalSince1970(seconds as f64)
}

#[expect(clippy::cast_possible_truncation, reason = "a date lies far within the range")]
fn seconds(date: &NSDate) -> i64 {
    date.timeIntervalSince1970().floor() as i64
}
