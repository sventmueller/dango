//! The updates of the thread every path's mapper writes alike.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ide_thread::{
    AgentMessage, EntryKind, ErrorKind, Lane, LimitStatus, Notice, RateLimit, Status, Thought, Thread, Todo,
    ToolOutput, ToolPatch, ToolStatus, Update, UserMessage,
};

/// From how much of a window used on a limit counts as close.
const WARNING_SHARE: f64 = 0.8;

/// The origin given out last.
static ORIGIN: AtomicU64 = AtomicU64::new(0);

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

    pub fn next(&mut self, prefix: &str) -> String {
        self.last += 1;
        format!("{prefix}-{:x}-{}", self.origin, self.last)
    }

    /// The id of the `n`th request the session puts to the user, which no later session of the same thread gives
    /// another one: an answer to a request of a process that is gone finds nothing.
    pub fn request(&self, n: u64) -> String {
        format!("p{:x}-{n}", self.origin)
    }

    /// `notice` in the thread, at `at`.
    pub fn notice(&mut self, notice: Notice, at: SystemTime) -> Update {
        put(self.next("notice"), at, EntryKind::Notice(notice))
    }

    /// The notice of a failure, at `at`.
    pub fn error(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Update {
        self.notice(Notice::Error { kind, message }, at)
    }
}

/// The origin of the [`Keys`] of a session that starts now: above every earlier one, those of processes before this one
/// included as it begins with the time, so a session that goes on with a thread never takes up its keys.
pub fn new_origin() -> u64 {
    let now = nanos(SystemTime::now());
    let above = |last: u64| now.max(last.saturating_add(1));
    let last = ORIGIN.try_update(Ordering::Relaxed, Ordering::Relaxed, |last| Some(above(last)));
    above(last.unwrap_or_default())
}

/// `at` in nanoseconds after 1970, which is none for an earlier one.
fn nanos(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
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

/// The turn the user's `message` begins, which the entry `key` shows.
pub fn begun(key: &str, message: &UserMessage, at: SystemTime) -> [Update; 2] {
    let entry = EntryKind::UserMessage(message.clone());
    [put(key.to_owned(), at, entry), Update::Status(Status::Running)]
}

/// The kinds of entry an agent's text streams into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Message,
    Thought,
}

impl Stream {
    /// The entry before any text came.
    pub fn entry(self) -> EntryKind {
        match self {
            Stream::Message => EntryKind::AgentMessage(AgentMessage {
                streaming: true,
                ..AgentMessage::default()
            }),
            Stream::Thought => EntryKind::Thought(Thought {
                streaming: true,
                ..Thought::default()
            }),
        }
    }
}

/// Ends the streaming entries under `keys`, in their order, keeping the text they streamed.
pub fn finish_all(keys: impl IntoIterator<Item = String>, at: SystemTime) -> Vec<Update> {
    keys.into_iter()
        .map(|key| Update::Finish { key, text: None, at })
        .collect()
}

/// The to-do list `list` as the thread's own and as the entry `key`.
pub fn todos(key: String, list: Vec<Todo>, at: SystemTime) -> Vec<Update> {
    vec![Update::Todos(list.clone()), put(key, at, EntryKind::Todos(list))]
}

/// Ends the tool call `key` with `status`, as its turn is over without the agent having ended it.
pub fn close_tool(key: String, status: ToolStatus, at: SystemTime) -> Update {
    let patch = ToolPatch {
        status: Some(status),
        ended: Some(at),
        ..ToolPatch::default()
    };
    Update::Tool { key, patch }
}

/// What a command wrote, where the agent sends both its outputs as one.
pub fn terminal(output: impl Into<ide_thread::Text>) -> ToolOutput {
    ToolOutput::Terminal {
        stdout: output.into(),
        stderr: String::new(),
        interrupted: false,
    }
}

/// What the thread says of a failed turn whose agent gave `reason`, which may be empty.
pub fn failure(reason: String) -> String {
    if reason.is_empty() { "failed".into() } else { reason }
}

/// Where a usage window of the plan stands of which the share `used` is used up; `reached` when the agent says itself
/// that nothing is left.
pub fn limit_status(reached: bool, used: Option<f64>) -> LimitStatus {
    match used {
        _ if reached => LimitStatus::Rejected,
        Some(share) if share >= 1.0 => LimitStatus::Rejected,
        Some(share) if share >= WARNING_SHARE => LimitStatus::Warning,
        _ => LimitStatus::Allowed,
    }
}

/// The usage window `limit`, with a notice in the thread when it is close to or at its limit.
pub fn rate_limit(limit: RateLimit, at: SystemTime) -> Vec<Update> {
    let mut out = vec![Update::RateLimit(limit.clone())];
    if limit.status != LimitStatus::Allowed {
        let key = format!("limit:{}:{:?}", limit.window, limit.status);
        out.push(put(key, at, EntryKind::Notice(Notice::RateLimit(limit))));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ide_thread::ThreadId;

    use super::*;

    #[test]
    fn keys_differ_within_a_mapper_and_between_two() {
        let at = SystemTime::UNIX_EPOCH;
        let mut keys = Keys::new(26);
        assert_eq!(keys.next("user"), "user-1a-1");
        assert_eq!(keys.request(4), "p1a-4");
        assert!(matches!(
            keys.error(ErrorKind::Api, "no".into(), at),
            Update::Put { key: Some(key), .. } if key == "notice-1a-2"
        ));
        assert_eq!(Keys::new(27).next("user"), "user-1b-1");
    }

    #[test]
    fn an_origin_is_above_every_earlier_one_also_after_a_restart() {
        let before = nanos(SystemTime::now());
        let (one, two) = (new_origin(), new_origin());
        assert!(one >= before, "above what any process before counted");
        assert!(two > one);
        assert_ne!(Keys::new(one).request(1), Keys::new(two).request(1));
        assert_eq!(nanos(SystemTime::UNIX_EPOCH - Duration::from_secs(1)), 0);
    }

    #[test]
    fn a_window_close_to_its_limit_is_told_in_the_thread() {
        assert_eq!(limit_status(false, None), LimitStatus::Allowed);
        assert_eq!(limit_status(false, Some(0.79)), LimitStatus::Allowed);
        assert_eq!(limit_status(false, Some(0.8)), LimitStatus::Warning);
        assert_eq!(limit_status(false, Some(1.0)), LimitStatus::Rejected);
        assert_eq!(limit_status(true, None), LimitStatus::Rejected);
        let limit = |status| RateLimit {
            window: "weekly".into(),
            status,
            utilization: None,
            resets_at: None,
        };
        let at = SystemTime::UNIX_EPOCH;
        assert_eq!(rate_limit(limit(LimitStatus::Allowed), at).len(), 1);
        let close = rate_limit(limit(LimitStatus::Warning), at);
        assert!(matches!(&close[1], Update::Put { key: Some(key), .. } if key == "limit:weekly:Warning"));
    }

    #[test]
    fn text_streams_into_an_empty_entry_of_its_kind() {
        let mut thread = Thread::new(ThreadId::from("t"), "agent", "/p");
        let at = SystemTime::UNIX_EPOCH;
        for (key, stream) in [("m", Stream::Message), ("t", Stream::Thought)] {
            thread.apply_all([put(key.into(), at, stream.entry())]);
            thread.apply_all([Update::Append {
                key: key.into(),
                text: "so".into(),
            }]);
        }
        let kind = |key: &str| &thread.entry_by_key(key).unwrap().kind;
        assert!(matches!(kind("m"), EntryKind::AgentMessage(m) if m.streaming && &*m.markdown == "so"));
        assert!(matches!(kind("t"), EntryKind::Thought(t) if t.streaming && &*t.text == "so"));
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
