//! What the output tab shows and how its reads take turns, without the views.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ide_thread::TaskStatus;

use crate::task_output::{Change, Found, MAX_SHOWN};

/// How many reads follow the end of the task, for the file the agent names with it.
const AFTER_END: u8 = 2;
/// After how long a read that has not answered no longer holds the next one back.
const STALE: Duration = Duration::from_secs(5);

/// The output on view: a file and how far it is read, or else the agent's text.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    pub(crate) file: Option<(PathBuf, u64)>,
    /// The agent's text as shown, which the next one extends; empty while a file shows.
    text: String,
}

impl Shown {
    /// Takes what a read found and says what changes on view.
    pub(crate) fn take(&mut self, found: Found) -> Change {
        match found {
            Found::File { path, read, change } => {
                let same = self.file.as_ref().is_some_and(|(shown, _)| *shown == path);
                self.file = Some((path, read));
                self.text.clear();
                match change {
                    Change::Append(added) if !same => Change::Replace(added),
                    change => change,
                }
            }
            Found::Text(text) => {
                let change = if self.file.take().is_some() {
                    Change::Replace(text.clone())
                } else {
                    crate::task_output::change(&self.text, &text)
                };
                self.text = text;
                change
            }
            Found::Nothing => {
                self.file = None;
                self.text.clear();
                Change::Replace(String::new())
            }
        }
    }

    /// Notes that the view holds `length` characters after an append; past twice what a read shows, the next read of
    /// the file starts over at its end.
    pub(crate) fn appended(&mut self, length: u64) {
        if length > 2 * MAX_SHOWN {
            self.file = None;
        }
    }
}

/// The reads of a tab: the number of the latest, when it started while it runs, and how many followed the task's end.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    latest: u64,
    reading: Option<Instant>,
    after_end: u8,
}

impl Reads {
    /// Whether the tab stops reading: the task ended and the reads after it are done.
    pub(crate) fn over(&self) -> bool {
        self.after_end > AFTER_END
    }

    /// Whether a read runs at `now` that is not yet too old to hold the next one back.
    pub(crate) fn waiting(&self, now: Instant) -> bool {
        self.reading
            .is_some_and(|since| now.saturating_duration_since(since) < STALE)
    }

    /// Starts a read at `now`, after the task's end when `ended`; its number.
    pub(crate) fn start(&mut self, now: Instant, ended: bool) -> u64 {
        if ended {
            self.after_end = self.after_end.saturating_add(1);
        }
        self.latest += 1;
        self.reading = Some(now);
        self.latest
    }

    /// Whether read `read` answered as the latest, which ends the wait; an older one is dropped.
    pub(crate) fn answered(&mut self, read: u64) -> bool {
        if read != self.latest {
            return false;
        }
        self.reading = None;
        true
    }
}

/// Whether a task has ended: its status says so, or, while the agent has not listed it yet, its session is gone.
pub(crate) fn ended(status: Option<TaskStatus>, has_session: bool) -> bool {
    status.map_or(!has_session, TaskStatus::is_final)
}

/// Whether a scroll view whose visible part ends at `visible_bottom` shows the end of a document `height` tall.
pub(crate) fn at_end(visible_bottom: f64, height: f64) -> bool {
    visible_bottom >= height - 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, read: u64, change: Change) -> Found {
        Found::File {
            path: PathBuf::from(path),
            read,
            change,
        }
    }

    #[test]
    fn text_that_grows_is_appended_and_text_that_differs_replaces() {
        let mut shown = Shown::default();
        assert_eq!(shown.take(Found::Text("a".into())), Change::Replace("a".into()));
        assert_eq!(shown.take(Found::Text("ab".into())), Change::Append("b".into()));
        assert_eq!(shown.take(Found::Text("ab".into())), Change::Same);
        assert_eq!(shown.take(Found::Text("x".into())), Change::Replace("x".into()));
    }

    #[test]
    fn the_first_read_of_a_file_replaces_what_showed_and_later_reads_append() {
        let mut shown = Shown::default();
        shown.take(Found::Text("streamed".into()));
        let first = shown.take(file("/tmp/out", 3, Change::Append("one".into())));
        assert_eq!(first, Change::Replace("one".into()));
        let next = shown.take(file("/tmp/out", 6, Change::Append("two".into())));
        assert_eq!(next, Change::Append("two".into()));
        assert_eq!(shown.file, Some((PathBuf::from("/tmp/out"), 6)));
    }

    #[test]
    fn another_file_starts_over() {
        let mut shown = Shown::default();
        shown.take(file("/tmp/a", 1, Change::Append("a".into())));
        let other = shown.take(file("/tmp/b", 1, Change::Append("b".into())));
        assert_eq!(other, Change::Replace("b".into()));
    }

    #[test]
    fn text_after_a_file_replaces_it_whole_even_when_it_extends_the_text_before() {
        let mut shown = Shown::default();
        shown.take(Found::Text("ab".into()));
        shown.take(file("/tmp/a", 1, Change::Append("x".into())));
        assert_eq!(shown.take(Found::Text("abc".into())), Change::Replace("abc".into()));
        assert_eq!(shown.file, None);
    }

    #[test]
    fn nothing_found_clears_the_view_and_forgets_the_file() {
        let mut shown = Shown::default();
        shown.take(file("/tmp/a", 1, Change::Append("x".into())));
        assert_eq!(shown.take(Found::Nothing), Change::Replace(String::new()));
        assert_eq!(shown.file, None);
        assert_eq!(shown.take(Found::Text("x".into())), Change::Replace("x".into()));
    }

    #[test]
    fn a_view_grown_past_twice_the_shown_maximum_reads_the_file_anew() {
        let mut shown = Shown::default();
        shown.take(file("/tmp/a", 1, Change::Append("x".into())));
        shown.appended(2 * MAX_SHOWN);
        assert!(shown.file.is_some());
        shown.appended(2 * MAX_SHOWN + 1);
        assert_eq!(shown.file, None);
    }

    #[test]
    fn only_the_latest_read_is_taken_and_ends_the_wait() {
        let now = Instant::now();
        let mut reads = Reads::default();
        let first = reads.start(now, false);
        let second = reads.start(now, false);
        assert!(reads.waiting(now));
        assert!(!reads.answered(first));
        assert!(reads.waiting(now));
        assert!(reads.answered(second));
        assert!(!reads.waiting(now));
    }

    #[test]
    fn a_read_that_hangs_holds_the_next_back_only_until_it_is_stale() {
        let now = Instant::now();
        let mut reads = Reads::default();
        reads.start(now, false);
        assert!(reads.waiting(now + STALE - Duration::from_millis(1)));
        assert!(!reads.waiting(now + STALE));
    }

    #[test]
    fn reading_stops_after_the_reads_that_follow_the_end() {
        let now = Instant::now();
        let mut reads = Reads::default();
        reads.start(now, false);
        for _ in 0..AFTER_END {
            reads.start(now, true);
            assert!(!reads.over());
        }
        reads.start(now, true);
        assert!(reads.over());
    }

    #[test]
    fn a_task_not_yet_listed_has_ended_only_once_its_session_is_gone() {
        assert!(!ended(None, true));
        assert!(ended(None, false));
        assert!(!ended(Some(TaskStatus::Running), false));
        assert!(ended(Some(TaskStatus::Failed), true));
    }

    #[test]
    fn the_end_counts_within_a_few_points_of_the_document_bottom() {
        assert!(at_end(96.0, 100.0));
        assert!(at_end(120.0, 100.0));
        assert!(!at_end(95.0, 100.0));
    }
}
