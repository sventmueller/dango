//! An agent tab's record built on a worker thread from the tab's shared thread: its JSON, the `Wait` records of the
//! requests that wait, and what to write, the whole thread or only its tail.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Weak};

use ide_companion::{
    Request, RequestKind, TAIL_BYTES, THREAD_BYTES, ThreadTail, ThreadView, fit, to_json, wait_record, whole_json,
};
use ide_thread::Thread;

use super::mask::{Masks, mask};
use crate::view::{Head, view, with_settings};

/// What a record is built from that can change, so a tab with the same key needs no new record.
#[derive(Clone)]
pub(super) struct Key {
    /// The tab's thread, which the tab replaces with each change.
    thread: Weak<Thread>,
    pub(super) head: Head,
    settings: ide_ui_agent::Settings,
    /// The workspace's name, which titles the notices.
    name: String,
}

impl Key {
    pub(super) fn new(thread: &Arc<Thread>, head: Head, settings: ide_ui_agent::Settings, name: String) -> Key {
        Key {
            thread: Arc::downgrade(thread),
            head,
            settings,
            name,
        }
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        Weak::ptr_eq(&self.thread, &other.thread)
            && self.head == other.head
            && self.settings == other.settings
            && self.name == other.name
    }
}

/// A request that waits, as its `Wait` record says it.
#[derive(Clone)]
pub(super) struct Wait {
    pub(super) record: String,
    pub(super) title: String,
    pub(super) text: String,
    pub(super) session: String,
    /// The request's entry with the ids of its choices that allow once and refuse, for an `Ask` record.
    pub(super) ask: Option<(u64, String, String)>,
    /// The request's [`Request::token`], which an answer from the notification names.
    pub(super) token: String,
}

/// What a worker builds a record from.
pub(super) struct Job {
    pub(super) key: Key,
    pub(super) thread: Arc<Thread>,
    /// The whole thread as last saved, with its revision.
    pub(super) base: Option<(u64, Arc<ThreadView>)>,
    /// The hash of the JSON last built.
    pub(super) last: Option<u64>,
    /// The revision a write gets.
    pub(super) revision: u64,
    pub(super) masks: Masks,
}

/// A thread's records as built.
pub(super) struct Built {
    pub(super) key: Key,
    pub(super) hash: u64,
    /// The agent still writes a line.
    pub(super) streaming: bool,
    pub(super) waits: Vec<Wait>,
    /// What to save; `None` when the thread's JSON is the one built last.
    pub(super) write: Option<Write>,
    pub(super) masks: Masks,
}

/// What a write saves: the tail record, and the thread record when the write saves the whole thread.
pub(super) struct Write {
    pub(super) revision: u64,
    pub(super) tail: String,
    /// The whole thread as the thread record holds it.
    pub(super) thread: Option<String>,
    /// The whole thread from then on, with its revision, when this write saves it.
    pub(super) base: Option<(u64, Arc<ThreadView>)>,
}

/// Builds `job`'s record.
pub(super) fn build(job: Job) -> Built {
    let Job {
        key,
        thread,
        base,
        last,
        revision,
        mut masks,
    } = job;
    let mut built = view(key.head.clone(), &thread);
    with_settings(&mut built, key.settings.clone());
    // Masking only the lines that fit keeps its cost bounded; the masks can lengthen them, hence the second fit.
    fit(&mut built, THREAD_BYTES);
    mask(&mut built, &mut masks);
    let json = fit(&mut built, THREAD_BYTES);
    let mut hasher = DefaultHasher::new();
    json.hash(&mut hasher);
    let hash = hasher.finish();
    let streaming = built.lines.iter().any(|line| line.streaming);
    let waits = waits(&built, &key.head.session, &key.name);
    let write = (last != Some(hash)).then(|| write(built, base, revision, streaming));
    Built {
        key,
        hash,
        streaming,
        waits,
        write,
        masks,
    }
}

/// What to save of `now` as revision `revision` over the whole thread `base`: only the tail while the agent writes and
/// the tail is small, else the whole thread with a tail for a reader that has the base.
fn write(now: ThreadView, base: Option<(u64, Arc<ThreadView>)>, revision: u64, streaming: bool) -> Write {
    let tail = base.map(|(at, base)| ThreadTail::between(&base, at, &now, revision));
    if streaming && let Some(tail) = &tail {
        let tail = to_json(tail);
        if tail.len() <= TAIL_BYTES {
            return Write {
                revision,
                tail,
                thread: None,
                base: None,
            };
        }
    }
    let rebased = tail
        .map(|tail| to_json(&ThreadTail { rebased: true, ..tail }))
        .filter(|tail| tail.len() <= TAIL_BYTES);
    let tail = rebased.unwrap_or_else(|| to_json(&ThreadTail::whole(revision, &now)));
    Write {
        revision,
        tail,
        thread: Some(whole_json(&now, revision)),
        base: Some((revision, Arc::new(now))),
    }
}

/// The `Wait` records of `thread`'s requests, in session `session` of the workspace named `name`.
fn waits(thread: &ThreadView, session: &str, name: &str) -> Vec<Wait> {
    // A question still streaming in has no answers yet, and its notice would stay without its text.
    let ready = thread.requests.iter().filter(|request| !request.choices.is_empty());
    ready
        .map(|request| Wait {
            record: wait_record(session, &request.token),
            title: format!("{name} · {}", thread.title),
            text: request.title.clone(),
            session: session.to_owned(),
            ask: ask_of(request).map(|(allow, deny)| (request.entry, allow, deny)),
            token: request.token.clone(),
        })
        .collect()
}

/// The choices of permission request `request` that allow it once and refuse it once, when it has both.
fn ask_of(request: &Request) -> Option<(String, String)> {
    if request.kind != RequestKind::Permission {
        return None;
    }
    let allow = request.choices.iter().find(|c| c.allows && !c.always)?;
    let deny = request.choices.iter().find(|c| !c.allows && !c.always)?;
    Some((allow.id.clone(), deny.id.clone()))
}

#[cfg(test)]
mod tests {
    use ide_companion::{Choice, Line, Role, from_json};

    use super::*;

    fn choice(id: &str, allows: bool, always: bool) -> Choice {
        Choice {
            id: id.into(),
            label: id.into(),
            allows,
            always,
        }
    }

    fn request(kind: RequestKind, choices: Vec<Choice>) -> Request {
        Request {
            entry: 3,
            kind,
            title: "Run ls".into(),
            detail: String::new(),
            choices,
            takes_text: false,
            questions: Vec::new(),
            token: "t".into(),
            declinable: false,
        }
    }

    #[test]
    fn a_permission_asks_with_its_once_allowing_and_its_refusing_choice() {
        let choices = vec![
            choice("always", true, true),
            choice("once", true, false),
            choice("deny", false, false),
        ];
        assert_eq!(
            ask_of(&request(RequestKind::Permission, choices.clone())),
            Some(("once".to_owned(), "deny".to_owned()))
        );
        assert_eq!(ask_of(&request(RequestKind::Question, choices)), None);
        let deny_always_first = vec![
            choice("once", true, false),
            choice("never", false, true),
            choice("deny", false, false),
        ];
        assert_eq!(
            ask_of(&request(RequestKind::Permission, deny_always_first)),
            Some(("once".to_owned(), "deny".to_owned())),
            "a notification never refuses for good"
        );
        let only_always = vec![choice("always", true, true), choice("deny", false, false)];
        assert_eq!(ask_of(&request(RequestKind::Permission, only_always)), None);
        assert_eq!(
            ask_of(&request(RequestKind::Permission, vec![choice("once", true, false)])),
            None
        );
    }

    /// A thread of `texts` whose last line is still written when `streaming`.
    fn thread(texts: &[&str], streaming: bool) -> ThreadView {
        let lines = (0u64..).zip(texts).map(|(id, text)| Line {
            id,
            role: Role::Agent,
            text: (*text).into(),
            tool: None,
            streaming: streaming && id + 1 == texts.len() as u64,
        });
        ThreadView {
            session: "a-1".into(),
            lines: lines.collect(),
            ..ThreadView::default()
        }
    }

    #[test]
    fn a_thread_the_agent_writes_goes_as_its_tail_and_whole_once_it_is_done() {
        let base = Arc::new(thread(&["a", "b"], false));
        let writing = thread(&["a", "b", "c"], true);
        let tail = write(writing.clone(), Some((5, base.clone())), 6, true);
        assert!(tail.thread.is_none() && tail.base.is_none());
        let read: ThreadTail = from_json(&tail.tail).expect("a tail");
        assert_eq!(
            (read.revision, read.base, read.rebased, read.view.lines.len()),
            (6, 5, false, 1)
        );
        assert_eq!(read.apply(&base), Some(writing));
        let done = thread(&["a", "b", "cd"], false);
        let whole = write(done.clone(), Some((5, base.clone())), 7, false);
        assert_eq!(whole.thread, Some(whole_json(&done, 7)));
        assert_eq!(
            whole.base.as_ref().map(|(at, view)| (*at, (**view).clone())),
            Some((7, done.clone()))
        );
        let read: ThreadTail = from_json(&whole.tail).expect("a tail");
        assert!(read.rebased && read.base == 5);
        assert_eq!(read.apply(&base), Some(done.clone()));
        let fresh = write(done.clone(), None, 8, true);
        let read: ThreadTail = from_json(&fresh.tail).expect("a tail");
        assert_eq!((read.base, read.rebased), (8, true));
        let long = thread(&["a", "b", &"x".repeat(TAIL_BYTES)], true);
        let rewritten = write(long.clone(), Some((5, base)), 9, true);
        assert!(rewritten.thread.is_some());
    }
}
