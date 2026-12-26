//! The factory's answers kept between the views' reads (E430, E460): a read hands out the last one with its ages as of
//! now, and a new one counts as news only where it says something else of the orders.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::SystemTime;

use ide_leitstand::wire::Kept;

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
    question: Question,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Question {
    #[default]
    None,
    UnderWay {
        /// The orders changed meanwhile, so its answer may be from before that.
        outdated: bool,
        /// The app changed the kept answer itself meanwhile, so the one that comes says less.
        amended: bool,
    },
}

impl Question {
    /// Notes that the question goes out; false while one is under way.
    fn ask(&mut self) -> bool {
        let free = *self == Question::None;
        if free {
            *self = Question::UnderWay {
                outdated: false,
                amended: false,
            };
        }
        free
    }

    fn outdate(&mut self) {
        if let Question::UnderWay { outdated, .. } = self {
            *outdated = true;
        }
    }

    fn amend(&mut self) {
        if let Question::UnderWay { amended, .. } = self {
            *amended = true;
        }
    }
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
        let ask = entry.question.ask();
        let read = match &entry.last {
            None => Read::Waiting,
            Some((None, _)) => Read::Unreached,
            Some((Some(answer), came)) => match answer.downcast_ref::<T>() {
                Some(answer) => {
                    let mut answer = answer.clone();
                    // A clock that was set back ages nothing.
                    let since = now.duration_since(*came).unwrap_or_default();
                    answer.age(u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
                    Read::Answer(answer)
                }
                None => Read::Waiting,
            },
        };
        (read, ask)
    }

    /// The answer kept for `key`, without asking for a new one.
    pub(super) fn known<T: Kept>(&self, key: &str) -> Option<T> {
        let entries = self.0.borrow();
        let (answer, _) = entries.get(key)?.last.as_ref()?;
        answer.as_ref()?.downcast_ref::<T>().cloned()
    }

    /// Keeps `answer`, which came at `now`, for `key`; `None` is that the server gave none.
    pub(super) fn keep<T: Kept>(&self, key: &str, answer: Option<T>, now: SystemTime) -> Came {
        let mut entries = self.0.borrow_mut();
        let entry = entries.entry(key.to_string()).or_default();
        let (outdated, amended) = match std::mem::take(&mut entry.question) {
            Question::None => (false, false),
            Question::UnderWay { outdated, amended } => (outdated, amended),
        };
        if amended && answer.is_some() {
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
            entry.question.amend();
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
            entry.question.outdate();
        }
    }

    /// Forgets every answer, as when a server came or went.
    pub(super) fn forget(&self) {
        self.0.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests;
