//! A thread rebuilt from the server's messages while the event stream went on: the messages are a picture of some
//! moment of the reading, so what the thread shows of the time since stays where the picture lacks it.

use std::collections::{HashMap, HashSet};

use ide_thread::{Entry, EntryId, EntryKind, Lane, Thread, ToolPatch, ToolStatus, Update};

/// What the thread shows beside the messages read.
pub(crate) struct Live<'a> {
    pub(crate) thread: &'a Thread,
    /// The newest entry as the reading began; every later one came with the stream or the user since.
    pub(crate) since: Option<EntryId>,
    /// The keys of older entries that stay all the same, such as a message the server has not answered yet.
    pub(crate) keep: HashSet<String>,
    /// Changes of tool calls that began in the gap, so that the thread had no card for them.
    pub(crate) missed: Vec<(String, ToolPatch)>,
}

/// The number of the newest entry of `thread`.
pub(crate) fn newest(thread: &Thread) -> Option<EntryId> {
    thread.entries(&Lane::Main).iter().map(|entry| entry.id).max()
}

fn unsettled(kind: &EntryKind) -> bool {
    matches!(kind, EntryKind::ToolCall(call) if !matches!(call.status, ToolStatus::Completed | ToolStatus::Failed))
}

/// Whether the entry read has no words yet: the server stores a text once it is whole.
fn unwritten(kind: &EntryKind) -> bool {
    match kind {
        EntryKind::AgentMessage(message) => message.markdown.is_empty(),
        EntryKind::Thought(thought) => thought.text.is_empty(),
        _ => false,
    }
}

/// Whether the thread's `live` entry is further than the one `read` of the same key.
fn further(live: &EntryKind, read: &EntryKind) -> bool {
    match (live, read) {
        (EntryKind::ToolCall(_), EntryKind::ToolCall(_)) => unsettled(read) && !unsettled(live),
        _ => unwritten(read) && !unwritten(live),
    }
}

fn shown(entry: &Entry) -> Vec<Update> {
    let put = Update::Put {
        lane: Lane::Main,
        key: entry.key().map(str::to_owned),
        at: entry.at,
        entry: entry.kind.clone(),
    };
    let chained = entry.key().zip(entry.uuid.as_deref());
    let chain = chained.map(|(key, uuid)| super::chain(key.to_owned(), uuid));
    std::iter::once(put).chain(chain).collect()
}

/// The updates that show `history`, the entries of the messages read, with what `live` has beyond them.
pub(crate) fn rebuilt(history: Vec<Update>, live: Live) -> Vec<Update> {
    let entries = live.thread.entries(&Lane::Main);
    let known: HashMap<&str, &Entry> = (entries.iter())
        .filter_map(|entry| entry.key().map(|key| (key, &**entry)))
        .collect();
    let mut out = Vec::new();
    let mut read = HashSet::new();
    let mut open = HashSet::new();
    let mut from_live = HashSet::new();
    let mut notices = Vec::new();
    for update in history {
        match update {
            Update::Put {
                key: Some(key),
                at,
                lane,
                entry,
            } => {
                read.insert(key.clone());
                if let EntryKind::Notice(notice) = &entry {
                    notices.push((notice.clone(), at));
                }
                if let Some(ours) = known.get(key.as_str()).filter(|ours| further(&ours.kind, &entry)) {
                    from_live.insert(key);
                    out.extend(shown(ours));
                    continue;
                }
                if matches!(entry, EntryKind::AgentMessage(_)) && unwritten(&entry) {
                    continue;
                }
                if unsettled(&entry) {
                    open.insert(key.clone());
                }
                let key = Some(key);
                out.push(Update::Put { lane, key, at, entry });
            }
            Update::Finish { key, .. } if from_live.contains(&key) => {}
            update => out.push(update),
        }
    }
    let told = |entry: &Entry| match &entry.kind {
        EntryKind::UserMessage(_) => (entry.uuid.as_ref()).is_some_and(|id| read.contains(&format!("user:{id}"))),
        EntryKind::Notice(notice) => notices.iter().any(|(told, at)| told == notice && *at >= entry.at),
        _ => false,
    };
    for entry in entries {
        let stays = Some(entry.id) > live.since || entry.key().is_some_and(|key| live.keep.contains(key));
        if !stays || entry.key().is_some_and(|key| read.contains(key)) || told(entry) {
            continue;
        }
        if let EntryKind::Todos(list) = &entry.kind {
            out.push(Update::Todos(list.clone()));
        }
        out.extend(shown(entry));
    }
    let missed = live.missed.into_iter().filter(|(key, _)| open.contains(key));
    out.extend(missed.map(|(key, patch)| Update::Tool { key, patch }));
    out
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ide_thread::{AgentMessage, Notice, ThreadId, ToolCall, ToolKind, UserMessage};

    use super::super::put;
    use super::*;

    const AT: SystemTime = SystemTime::UNIX_EPOCH;

    fn said(text: &str) -> EntryKind {
        EntryKind::AgentMessage(AgentMessage {
            markdown: text.into(),
            streaming: false,
        })
    }

    fn call(status: ToolStatus) -> EntryKind {
        let mut call = ToolCall::new("c", "Bash", ToolKind::Execute);
        call.status = status;
        EntryKind::ToolCall(call)
    }

    /// The entries by key once `history` was laid under what the thread of `before` and `after` the start shows.
    fn after(
        before: Vec<Update>,
        after: Vec<Update>,
        history: Vec<Update>,
        missed: Vec<(String, ToolPatch)>,
    ) -> Vec<(String, EntryKind)> {
        let mut thread = Thread::new(ThreadId::from("t"), "opencode", "/w");
        thread.apply_all(before);
        let since = newest(&thread);
        thread.apply_all(after);
        let live = Live {
            thread: &thread,
            since,
            keep: HashSet::new(),
            missed,
        };
        let updates = std::iter::once(Update::Clear).chain(history).collect();
        let updates = rebuilt(updates, live);
        thread.apply_all(updates);
        let entries = thread.entries(&Lane::Main).iter();
        entries
            .map(|entry| (entry.key().unwrap_or_default().to_owned(), entry.kind.clone()))
            .collect()
    }

    #[test]
    fn what_streamed_since_the_reading_stays_and_what_was_there_before_goes() {
        let entries = after(
            vec![put("old".into(), AT, said("gone"))],
            vec![put("text:m:1".into(), AT, said("new"))],
            vec![put("text:m:0".into(), AT, said("read"))],
            Vec::new(),
        );
        assert_eq!(
            entries,
            [
                ("text:m:0".to_owned(), said("read")),
                ("text:m:1".to_owned(), said("new"))
            ]
        );
    }

    #[test]
    fn the_further_one_of_the_same_entry_shows() {
        let entries = after(
            vec![
                put("text:m:0".into(), AT, said("whole")),
                put("text:m:1".into(), AT, said("ha")),
                put("tool:m:a".into(), AT, call(ToolStatus::Completed)),
                put("tool:m:b".into(), AT, call(ToolStatus::InProgress)),
            ],
            Vec::new(),
            vec![
                put("text:m:0".into(), AT, said("")),
                put("text:m:1".into(), AT, said("half and whole")),
                put("tool:m:a".into(), AT, call(ToolStatus::InProgress)),
                put("tool:m:b".into(), AT, call(ToolStatus::Completed)),
                put("text:m:2".into(), AT, said("")),
            ],
            Vec::new(),
        );
        let kinds: Vec<EntryKind> = entries.into_iter().map(|(_, kind)| kind).collect();
        let settled = call(ToolStatus::Completed);
        assert_eq!(kinds, [said("whole"), said("half and whole"), settled.clone(), settled]);
    }

    #[test]
    fn the_end_of_a_call_the_gap_began_reaches_its_card() {
        let ended = ToolPatch {
            status: Some(ToolStatus::Completed),
            ..ToolPatch::default()
        };
        let history = vec![put("tool:m:a".into(), AT, call(ToolStatus::InProgress))];
        let entries = after(Vec::new(), Vec::new(), history, vec![("tool:m:a".into(), ended)]);
        assert!(matches!(&entries[0].1, EntryKind::ToolCall(call) if call.status == ToolStatus::Completed));
    }

    #[test]
    fn a_message_and_a_notice_the_messages_hold_too_show_once() {
        let user = || EntryKind::UserMessage(UserMessage::default());
        let stopped = || EntryKind::Notice(Notice::Interrupted);
        let live = vec![
            put("user-1".into(), AT, user()),
            super::super::chain("user-1".into(), "msg_1"),
            put("notice-1".into(), AT, stopped()),
            put("user-2".into(), AT, user()),
        ];
        let history = vec![
            put("user:msg_1".into(), AT, user()),
            put("idle:i".into(), AT, stopped()),
        ];
        let keys: Vec<String> = after(Vec::new(), live, history, Vec::new())
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["user:msg_1", "idle:i", "user-2"]);
    }
}
