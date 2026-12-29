//! Calendar, reminders and contacts as Apple's interfaces give them; the program that has macOS's leave implements this,
//! tests stand in for it.

use crate::people::Person;
use crate::wire::{Event, EventText, Place, Refused, Reminder, ReminderText, Source, Standing};

/// The calendars or lists that may be written.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// Where something new goes that names none.
    pub usual: Option<Place>,
    pub all: Vec<Place>,
}

pub trait Apple: Send + Sync {
    /// Whether macOS lets the source be read, without asking the user.
    fn standing(&self, source: Source) -> Standing;

    /// Has macOS ask the user, and waits for the answer.
    fn request(&self, source: Source) -> Standing;

    /// The events that touch the time between `from` and `to`, in seconds since 1970, the earliest first.
    fn events(&self, from: i64, to: i64) -> Result<Vec<Event>, Refused>;

    /// The open reminders, and with `done` also those done in the last 30 days.
    fn reminders(&self, done: bool) -> Result<Vec<Reminder>, Refused>;

    /// The event with `id` as it is now; [`Refused::Moved`] where it is gone.
    fn event(&self, id: &str) -> Result<Event, Refused>;

    fn reminder(&self, id: &str) -> Result<Reminder, Refused>;

    /// The calendars, or for [`Source::Reminders`] the lists.
    fn places(&self, source: Source) -> Result<Places, Refused>;

    /// Writes `event` into the calendar with the id of `place`, over the one occurrence `approved` or as a new one.
    /// The object that is written over must still pass [`still`].
    fn save_event(&self, approved: Option<&Event>, event: &EventText, place: &Place) -> Result<(), Refused>;

    fn save_reminder(&self, approved: Option<&Reminder>, reminder: &ReminderText, place: &Place)
    -> Result<(), Refused>;

    fn people(&self) -> Result<Vec<Person>, Refused>;
}

/// Refuses unless `now` is as the user `approved` it to be replaced, and nobody else takes part.
pub fn still(now: &Event, approved: &Event) -> Result<(), Refused> {
    if now.shared {
        Err(Refused::Shared)
    } else if now == approved {
        Ok(())
    } else {
        Err(Refused::Moved)
    }
}
