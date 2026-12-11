//! A thread's changes since its whole thread was last written (E241): while an agent writes, the Mac saves only the
//! lines that changed, as a second record of the thread's type named [`tail_record`], and an iPhone that holds the
//! thread's last whole text reads only that. Both records keep the type's one field, so the schema stays.

use serde::{Deserialize, Serialize};

use crate::control::{ThreadView, from_json, to_json};

/// The most bytes of JSON a tail takes before the Mac writes the whole thread again.
pub const TAIL_BYTES: usize = 32 * 1024;

/// The record name of the tail of the thread that is session `session` of the Macs' snapshots.
pub fn tail_record(session: &str) -> String {
    format!("tail-{session}")
}

/// What changed in a thread since the whole thread of revision `base` was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadTail {
    /// This write's revision, in milliseconds since 1970; a reader that has seen it reads nothing more.
    pub revision: u64,
    /// The revision of the whole thread it applies to.
    pub base: u64,
    /// The same write saved the whole thread too, which from then on is of this revision.
    pub rebased: bool,
    /// The id of the last line of the base that stays, `None` when none does.
    pub after: Option<u64>,
    /// The thread as it is now, with only the lines after `after`.
    pub view: ThreadView,
}

/// The whole thread as the thread record holds it, with its revision; an app before tails reads it as a
/// [`ThreadView`] and one of a Mac before tails has no revision.
#[derive(Serialize)]
struct Whole<'a> {
    revision: u64,
    #[serde(flatten)]
    view: &'a ThreadView,
}

#[derive(Deserialize)]
struct WholeRead {
    #[serde(default)]
    revision: u64,
    #[serde(flatten)]
    view: ThreadView,
}

/// `view` as the thread record of revision `revision` holds it.
pub fn whole_json(view: &ThreadView, revision: u64) -> String {
    to_json(&Whole { revision, view })
}

impl ThreadTail {
    /// The tail of write `revision` that turns `base`, the whole thread of revision `at`, into `now`.
    pub fn between(base: &ThreadView, at: u64, now: &ThreadView, revision: u64) -> ThreadTail {
        let start = now
            .lines
            .first()
            .and_then(|first| base.lines.iter().position(|line| line.id == first.id));
        let (kept, same) = start.map_or((0, 0), |start| {
            let same = base.lines[start..]
                .iter()
                .zip(&now.lines)
                .take_while(|(old, new)| old == new)
                .count();
            (start + same, same)
        });
        ThreadTail {
            revision,
            base: at,
            rebased: false,
            after: kept.checked_sub(1).map(|last| base.lines[last].id),
            view: ThreadView {
                lines: now.lines[same..].to_vec(),
                ..head(now)
            },
        }
    }

    /// The tail of write `revision` that saves `now` as the whole thread too, for a reader without an earlier base,
    /// which reads the whole thread with it.
    pub fn whole(revision: u64, now: &ThreadView) -> ThreadTail {
        ThreadTail {
            revision,
            base: revision,
            rebased: true,
            after: now.lines.last().map(|line| line.id),
            view: head(now),
        }
    }

    /// `base` with this tail applied; `None` when `base` lacks the line the tail continues after.
    pub fn apply(&self, base: &ThreadView) -> Option<ThreadView> {
        let kept = match self.after {
            None => 0,
            Some(after) => base.lines.iter().position(|line| line.id == after)? + 1,
        };
        let mut lines = base.lines[..kept].to_vec();
        lines.extend(self.view.lines.iter().cloned());
        Some(ThreadView {
            lines,
            ..self.view.clone()
        })
    }
}

/// `view` without its lines.
fn head(view: &ThreadView) -> ThreadView {
    ThreadView {
        session: view.session.clone(),
        workspace: view.workspace.clone(),
        title: view.title.clone(),
        agent: view.agent.clone(),
        status: view.status,
        lines: Vec::new(),
        requests: view.requests.clone(),
        model: view.model.clone(),
        effort: view.effort.clone(),
        models: view.models.clone(),
        efforts: view.efforts.clone(),
        tasks: view.tasks.clone(),
        compacting: view.compacting,
    }
}

/// What a reader holds of a thread, so it reads only the tail while it has the base.
#[derive(Debug, Default)]
pub struct ThreadCopy {
    /// The tail's revision last taken in.
    revision: Option<u64>,
    /// The revision of the whole thread and the thread itself, with the lines of earlier tails it kept.
    base: Option<(u64, ThreadView)>,
    /// The Mac wrote no tail, as one before tails, so only the whole thread tells.
    legacy: bool,
}

/// What reading a thread came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// Nothing changed since the last read, or the thread could not be read.
    Unchanged,
    /// The thread as it is now.
    Changed(Box<ThreadView>),
    /// The tail needs the whole thread, which the read did not ask for: read again with it.
    Whole,
}

/// A read of a thread's records: the text of each, `None` when it is missing or was not read.
#[derive(Debug, Default)]
pub struct ThreadRead {
    /// The [`tail_record`].
    pub tail: Option<String>,
    /// The thread record.
    pub thread: Option<String>,
    /// Whether the thread record was asked for.
    pub whole: bool,
}

impl ThreadCopy {
    /// Whether the next read needs the thread record too: while there is no base to apply a tail to.
    pub fn needs_whole(&self) -> bool {
        self.base.is_none() || self.legacy
    }

    /// Takes in `read`.
    pub fn take(&mut self, read: &ThreadRead) -> Taken {
        let thread = || read.thread.as_deref().and_then(from_json::<WholeRead>);
        let Some(tail) = read.tail.as_deref().and_then(from_json::<ThreadTail>) else {
            if !read.whole {
                self.legacy = true;
                return Taken::Whole;
            }
            self.forget();
            self.legacy = true;
            return thread().map_or(Taken::Unchanged, |whole| Taken::Changed(Box::new(whole.view)));
        };
        self.legacy = false;
        if self.revision == Some(tail.revision) {
            return Taken::Unchanged;
        }
        if let Some((at, base)) = &self.base
            && *at == tail.base
            && let Some(view) = tail.apply(base)
        {
            if tail.rebased {
                self.base = Some((tail.revision, view.clone()));
            }
            self.revision = Some(tail.revision);
            return Taken::Changed(Box::new(view));
        }
        if !read.whole {
            self.forget();
            return Taken::Whole;
        }
        let Some(WholeRead { revision: at, view }) = thread() else {
            self.forget();
            return Taken::Unchanged;
        };
        let now = if tail.rebased && tail.revision == at {
            Some(view.clone())
        } else if tail.base == at {
            tail.apply(&view)
        } else {
            None
        };
        // A tail that does not fit the whole thread, as when one of the two saves of a write failed, leaves the
        // thread as the whole record has it, and the next read looks again.
        self.revision = now.is_some().then_some(tail.revision);
        self.base = Some((at, view.clone()));
        Taken::Changed(Box::new(now.unwrap_or(view)))
    }

    fn forget(&mut self) {
        self.revision = None;
        self.base = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Status;
    use crate::control::{Line, Role};

    fn line(id: u64, text: &str) -> Line {
        Line {
            id,
            role: Role::Agent,
            text: text.into(),
            tool: None,
            streaming: false,
        }
    }

    fn thread(lines: Vec<Line>, status: Status) -> ThreadView {
        ThreadView {
            session: "a-1".into(),
            status,
            lines,
            ..ThreadView::default()
        }
    }

    fn read(tail: &ThreadTail, whole: Option<(&ThreadView, u64)>) -> ThreadRead {
        ThreadRead {
            tail: Some(to_json(tail)),
            thread: whole.map(|(view, at)| whole_json(view, at)),
            whole: whole.is_some(),
        }
    }

    fn changed(view: &ThreadView) -> Taken {
        Taken::Changed(Box::new(view.clone()))
    }

    #[test]
    fn a_tail_carries_only_the_lines_that_changed_and_applies_to_its_base() {
        let base = thread(vec![line(1, "a"), line(2, "b"), line(3, "c")], Status::Running);
        let now = thread(
            vec![line(1, "a"), line(2, "b"), line(3, "cd"), line(4, "e")],
            Status::Running,
        );
        let tail = ThreadTail::between(&base, 10, &now, 11);
        assert_eq!((tail.revision, tail.base, tail.after), (11, 10, Some(2)));
        assert_eq!(tail.view.lines, vec![line(3, "cd"), line(4, "e")]);
        assert_eq!(tail.apply(&base), Some(now.clone()));
        let trimmed = thread(vec![line(2, "b"), line(3, "cd")], Status::Idle);
        let tail = ThreadTail::between(&base, 10, &trimmed, 11);
        assert_eq!(tail.after, Some(2));
        let applied = tail.apply(&base).expect("applies");
        assert_eq!(applied.lines, vec![line(1, "a"), line(2, "b"), line(3, "cd")]);
        assert_eq!(applied.status, Status::Idle);
        let unrelated = thread(vec![line(9, "z")], Status::Idle);
        let tail = ThreadTail::between(&base, 10, &unrelated, 11);
        assert_eq!(tail.after, None);
        assert_eq!(tail.apply(&base), Some(unrelated));
        let other = ThreadTail {
            after: Some(42),
            ..ThreadTail::between(&base, 10, &now, 11)
        };
        assert_eq!(other.apply(&base), None);
    }

    #[test]
    fn a_reader_follows_tails_and_reads_the_whole_thread_only_when_its_base_changed() {
        let mut copy = ThreadCopy::default();
        assert!(copy.needs_whole());
        let first = thread(vec![line(1, "a")], Status::Running);
        let fresh = ThreadTail::whole(100, &first);
        assert_eq!(copy.take(&read(&fresh, Some((&first, 100)))), changed(&first));
        assert!(!copy.needs_whole());
        assert_eq!(copy.take(&read(&fresh, None)), Taken::Unchanged);
        let second = thread(vec![line(1, "ab")], Status::Running);
        let tail = ThreadTail::between(&first, 100, &second, 101);
        assert_eq!(copy.take(&read(&tail, None)), changed(&second));
        let third = thread(vec![line(1, "abc"), line(2, "d")], Status::Idle);
        let rebased = ThreadTail {
            rebased: true,
            ..ThreadTail::between(&first, 100, &third, 102)
        };
        assert_eq!(copy.take(&read(&rebased, None)), changed(&third));
        let fourth = thread(vec![line(1, "abc"), line(2, "de")], Status::Running);
        let tail = ThreadTail::between(&third, 102, &fourth, 103);
        assert_eq!(copy.take(&read(&tail, None)), changed(&fourth));
        let restarted = ThreadTail::whole(200, &fourth);
        assert_eq!(copy.take(&read(&restarted, None)), Taken::Whole);
        assert!(copy.needs_whole());
        assert_eq!(copy.take(&read(&restarted, Some((&fourth, 200)))), changed(&fourth));
        let fresh_reader = &mut ThreadCopy::default();
        assert_eq!(fresh_reader.take(&read(&tail, Some((&third, 102)))), changed(&fourth));
        assert_eq!(fresh_reader.take(&read(&tail, None)), Taken::Unchanged);
    }

    #[test]
    fn a_tail_that_does_not_fit_the_whole_thread_shows_the_whole_thread() {
        let mut copy = ThreadCopy::default();
        let old = thread(vec![line(1, "a")], Status::Idle);
        let newer = thread(vec![line(1, "ab")], Status::Idle);
        let tail = ThreadTail {
            rebased: true,
            ..ThreadTail::between(&old, 100, &newer, 101)
        };
        assert_eq!(copy.take(&read(&tail, Some((&old, 100)))), changed(&newer));
        let mut copy = ThreadCopy::default();
        assert_eq!(copy.take(&read(&tail, Some((&old, 99)))), changed(&old));
        assert!(!copy.needs_whole());
        assert_ne!(copy.take(&read(&tail, None)), Taken::Unchanged);
    }

    #[test]
    fn the_whole_thread_of_a_mac_before_tails_is_read_whole_and_older_apps_read_the_new_one() {
        let mut copy = ThreadCopy::default();
        let view = thread(vec![line(1, "a")], Status::Idle);
        let older = ThreadRead {
            thread: Some(to_json(&view)),
            whole: true,
            ..ThreadRead::default()
        };
        assert_eq!(copy.take(&older), changed(&view));
        assert!(copy.needs_whole());
        assert_eq!(copy.take(&ThreadRead::default()), Taken::Whole);
        assert_eq!(from_json::<ThreadView>(&whole_json(&view, 5)), Some(view));
        assert_eq!(tail_record("a-1"), "tail-a-1");
    }
}
