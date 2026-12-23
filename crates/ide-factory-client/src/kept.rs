//! The factory's answers kept between the views' reads (E430, E460): a read hands out the last one with its ages as of
//! now, and a new one counts as news only where it says something else of the orders.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::SystemTime;

use ide_agent_host::reach::Unreached;
use ide_leitstand::wire::Kept;
use serde_json::Value;

/// What a read finds: no answer yet, the last one, or that the server gave none.
#[derive(Debug, PartialEq)]
pub(crate) enum Read<T> {
    Waiting,
    Answer(T),
    Unreached,
}

impl<T> Read<T> {
    pub(crate) fn answer(self) -> Option<T> {
        match self {
            Read::Answer(answer) => Some(answer),
            Read::Waiting | Read::Unreached => None,
        }
    }
}

/// The last answer to each read, by the JSON of its call.
#[derive(Default)]
pub(super) struct Answers(RefCell<HashMap<String, Entry>>);

#[derive(Default)]
struct Entry {
    /// The answer as the type its call names, `None` inside where the server gave none.
    last: Option<(Option<Box<dyn Any>>, SystemTime)>,
    asking: bool,
    /// The orders changed while the question was under way, so its answer may be from before that.
    outdated: bool,
    /// The app changed the answer itself while the question was under way, so that answer says less than the kept one.
    amended: bool,
}

/// What an answer brought.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Came {
    /// It says something else than the one before.
    pub(super) news: bool,
    /// It may be from before a change, so the caller is to ask once more.
    pub(super) outdated: bool,
}

impl Answers {
    /// The answer kept for `key` as it reads at `now`, and whether the caller is to ask for a new one, as no question
    /// for it is under way.
    pub(super) fn read<T: Kept>(&self, key: &str, now: SystemTime) -> (Read<T>, bool) {
        let mut entries = self.0.borrow_mut();
        let entry = entries.entry(key.to_string()).or_default();
        let ask = !std::mem::replace(&mut entry.asking, true);
        let read = match &entry.last {
            None => Read::Waiting,
            Some((None, _)) => Read::Unreached,
            Some((Some(answer), came)) => match answer.downcast_ref::<T>() {
                Some(answer) => {
                    let mut answer = answer.clone();
                    let since = now.duration_since(*came).unwrap_or_default();
                    answer.age(u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
                    Read::Answer(answer)
                }
                None => Read::Waiting,
            },
        };
        (read, ask)
    }

    /// Keeps `answer`, which came at `now`, for `key`.
    pub(super) fn keep<T: Kept>(&self, key: &str, answer: Result<Value, Unreached>, now: SystemTime) -> Came {
        let answer: Option<T> = answer.ok().and_then(|value| serde_json::from_value(value).ok());
        let mut entries = self.0.borrow_mut();
        let entry = entries.entry(key.to_string()).or_default();
        entry.asking = false;
        let outdated = std::mem::take(&mut entry.outdated);
        if std::mem::take(&mut entry.amended) && answer.is_some() {
            return Came {
                news: false,
                outdated: true,
            };
        }
        let same = match (&entry.last, &answer) {
            (Some((Some(before), _)), Some(answer)) => before.downcast_ref::<T>() == Some(answer),
            (Some((None, _)), None) => true,
            _ => false,
        };
        entry.last = Some((answer.map(|answer| Box::new(answer) as Box<dyn Any>), now));
        Came { news: !same, outdated }
    }

    /// Lets the answer kept for `key` say what the app just told the server, before the server says so itself.
    pub(super) fn amend<T: Kept>(&self, key: &str, change: impl FnOnce(&mut T)) {
        if let Some(entry) = self.0.borrow_mut().get_mut(key) {
            entry.amended = entry.asking;
            if let Some((Some(answer), _)) = &mut entry.last
                && let Some(answer) = answer.downcast_mut::<T>()
            {
                change(answer);
            }
        }
    }

    /// The factory said that its orders changed: the answers under way may be from before that.
    pub(super) fn outdate(&self) {
        for entry in self.0.borrow_mut().values_mut() {
            entry.outdated = entry.asking;
        }
    }

    /// Forgets every answer, as when a server came or went.
    pub(super) fn forget(&self) {
        self.0.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests;
