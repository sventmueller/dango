//! The updates of the thread every path's mapper writes alike.

use std::time::{SystemTime, UNIX_EPOCH};

use ide_thread::{EntryKind, ErrorKind, Lane, Notice, Thread, Update, UserMessage};

/// The keys a mapper gives the entries the agent names none for; no mapper of another origin gives the same ones.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    origin: u64,
    last: u64,
}

impl Keys {
    pub fn new(origin: u64) -> Keys {
        Keys { origin, last: 0 }
    }

    /// A new key that begins with `prefix`.
    pub fn next(&mut self, prefix: &str) -> String {
        self.last += 1;
        format!("{prefix}-{:x}-{}", self.origin, self.last)
    }

    /// The id of the `n`th request the session puts to the user, which no later session of the same thread gives
    /// another one: an answer to a request of a process that is gone finds nothing.
    pub fn request(&self, n: u64) -> String {
        format!("p{:x}-{n}", self.origin)
    }

    /// The notice of a failure, at `at`.
    pub fn error(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Update {
        put(
            self.next("notice"),
            at,
            EntryKind::Notice(Notice::Error { kind, message }),
        )
    }
}

/// The origin of the [`Keys`] of a session that starts at `now`.
pub fn origin_at(now: SystemTime) -> u64 {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or_default()
}

/// The title `message` gives a thread that has none yet.
pub fn title_from_prompt(thread: &Thread, message: &UserMessage) -> Option<Update> {
    if !thread.title().is_empty() {
        return None;
    }
    let title = ide_thread::title_from(&message.text);
    (!title.is_empty()).then_some(Update::Title(title))
}

/// Puts `entry` under `key` into the main lane, at `at`.
pub fn put(key: String, at: SystemTime, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key),
        at,
        entry,
    }
}

/// Ends the streaming entries under `keys`, in their order, keeping the text they streamed.
pub fn finish_all(keys: impl IntoIterator<Item = String>, at: SystemTime) -> Vec<Update> {
    keys.into_iter()
        .map(|key| Update::Finish { key, text: None, at })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ide_thread::ThreadId;

    use super::*;

    #[test]
    fn keys_differ_within_a_mapper_and_between_two() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_nanos(26);
        let mut keys = Keys::new(origin_at(at));
        assert_eq!(keys.next("user"), "user-1a-1");
        assert_eq!(keys.request(4), "p1a-4");
        assert!(matches!(
            keys.error(ErrorKind::Api, "no".into(), at),
            Update::Put { key: Some(key), .. } if key == "notice-1a-2"
        ));
        assert_eq!(Keys::new(27).next("user"), "user-1b-1");
        assert_eq!(origin_at(SystemTime::UNIX_EPOCH - Duration::from_secs(1)), 0);
    }

    #[test]
    fn only_a_thread_without_a_title_takes_one_from_a_prompt() {
        let mut thread = Thread::new(ThreadId::from("t"), "agent", "/p");
        let message = |text: &str| UserMessage {
            text: text.into(),
            ..UserMessage::default()
        };
        assert_eq!(title_from_prompt(&thread, &message("  ")), None);
        let named = title_from_prompt(&thread, &message("Fix the build"));
        assert_eq!(named, Some(Update::Title("Fix the build".into())));
        thread.apply_all(named);
        assert_eq!(title_from_prompt(&thread, &message("Another")), None);
    }

    #[test]
    fn streams_end_in_the_order_given_and_entries_go_into_the_main_lane() {
        let at = SystemTime::UNIX_EPOCH;
        assert_eq!(
            finish_all(["b".to_string(), "a".to_string()], at),
            [
                Update::Finish {
                    key: "b".into(),
                    text: None,
                    at
                },
                Update::Finish {
                    key: "a".into(),
                    text: None,
                    at
                }
            ]
        );
        assert!(matches!(
            put("k".into(), at, EntryKind::Todos(Vec::new())),
            Update::Put { lane: Lane::Main, key: Some(key), .. } if key == "k"
        ));
    }
}
