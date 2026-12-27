//! Whether a turn ended because the plan of the session's account is used up.

use ide_thread::{EntryKind, Lane, LimitStatus, Notice, RateLimit, Thread};

/// The limit that refused the last turn of `thread`: a window that refuses requests now, unlike `before`, what the
/// session had reported when it started, and an error after the last message. Requests also go through a used up
/// window where the plan pays for more, so the window alone says nothing.
pub fn refused_by(thread: &Thread, before: &[RateLimit]) -> Option<RateLimit> {
    let failed = (thread.entries(&Lane::Main).iter().rev())
        .take_while(|entry| !matches!(entry.kind, EntryKind::UserMessage(_)))
        .any(|entry| matches!(entry.kind, EntryKind::Notice(Notice::Error { .. })));
    if !failed {
        return None;
    }
    (thread.rate_limits().iter())
        .filter(|limit| limit.status == LimitStatus::Rejected && !before.contains(limit))
        .max_by_key(|limit| limit.resets_at)
        .cloned()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use ide_thread::{ErrorKind, ThreadId, Update, UserMessage};

    use super::*;

    fn limit(window: &str, status: LimitStatus, resets: u64) -> RateLimit {
        RateLimit {
            window: window.into(),
            status,
            utilization: None,
            resets_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets)),
        }
    }

    fn put(thread: &mut Thread, key: &str, entry: EntryKind) {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: SystemTime::UNIX_EPOCH,
            entry,
        });
    }

    fn message(text: &str) -> EntryKind {
        EntryKind::UserMessage(UserMessage {
            text: text.into(),
            ..UserMessage::default()
        })
    }

    #[test]
    fn only_a_failed_turn_with_a_window_used_up_since_the_start_was_refused() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/p");
        put(&mut thread, "u1", message("go"));
        let five = limit("five_hour", LimitStatus::Rejected, 10);
        thread.apply(Update::RateLimit(five.clone()));
        assert_eq!(refused_by(&thread, &[]), None, "the turn went through");
        let error = Notice::Error {
            kind: ErrorKind::Turn,
            message: "limit".into(),
        };
        put(&mut thread, "e1", EntryKind::Notice(error));
        assert_eq!(refused_by(&thread, &[]), Some(five.clone()));
        assert_eq!(
            refused_by(&thread, std::slice::from_ref(&five)),
            None,
            "the account before"
        );
        let week = limit("seven_day", LimitStatus::Rejected, 99);
        thread.apply(Update::RateLimit(week.clone()));
        assert_eq!(refused_by(&thread, &[]), Some(week), "the one that lasts longest");
        put(&mut thread, "u2", message("again"));
        assert_eq!(refused_by(&thread, &[]), None, "an earlier turn failed");
    }
}
