//! Rows whose entry changes faster than its card is worth building: each one is brought up to date at once, then at
//! most once per interval with its latest state, so the last state always shows.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ide_thread::EntryId;

/// How often a streaming row may be brought up to date.
pub(super) const STREAMING: Duration = Duration::from_millis(150);
/// How often the row of a subagent's card may be built again for what the subagent does.
pub(super) const SUBAGENT: Duration = Duration::from_millis(250);

/// What to do with a row that changed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Now,
    /// It is brought up to date later; a timer has to fire after the duration given, if any.
    Later(Option<Duration>),
}

/// What a row that changed needs once it is brought up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bring {
    /// Its card takes the entry's latest state.
    Update,
    /// Its card is built again.
    Rebuild,
}

/// When each row was last brought up to date, and the rows that wait for it, with when and whether their cards have
/// to be built again.
#[derive(Default)]
pub(super) struct Pacer {
    last: HashMap<EntryId, Instant>,
    due: HashMap<EntryId, (Instant, bool)>,
    /// When the timer that is out fires.
    armed: Option<Instant>,
}

impl Pacer {
    /// Whether the row of `id`, which changed at `now`, may be brought up to date now, `every` after it last was, as
    /// `bring` says.
    pub(super) fn ask(&mut self, id: EntryId, every: Duration, bring: Bring, now: Instant) -> Ask {
        let build = bring == Bring::Rebuild;
        let last = self.last.get(&id).copied();
        if !self.due.contains_key(&id) && last.is_none_or(|last| now.duration_since(last) >= every) {
            self.last.insert(id, now);
            self.prune(now);
            return Ask::Now;
        }
        let at = last.map_or(now, |last| last + every);
        let (at, _) = *self
            .due
            .entry(id)
            .and_modify(|(due, rebuild)| {
                *due = (*due).min(at);
                *rebuild |= build;
            })
            .or_insert((at, build));
        if self.armed.is_some_and(|armed| armed <= at) {
            return Ask::Later(None);
        }
        self.armed = Some(at);
        Ask::Later(Some(at.saturating_duration_since(now)))
    }

    /// The rows due at `now`, which count as brought up to date then, each with whether its card has to be built
    /// again; and when the timer has to fire next.
    pub(super) fn take_due(&mut self, now: Instant) -> (Vec<(EntryId, bool)>, Option<Duration>) {
        let due: Vec<(EntryId, bool)> = self
            .due
            .iter()
            .filter(|(_, (at, _))| *at <= now)
            .map(|(id, (_, build))| (*id, *build))
            .collect();
        for (id, _) in &due {
            self.due.remove(id);
            self.last.insert(*id, now);
        }
        self.armed = self.due.values().map(|(at, _)| *at).min();
        (due, self.armed.map(|at| at.saturating_duration_since(now)))
    }

    /// The row of `id` showed its latest state at `now` by other means, so nothing of it waits.
    pub(super) fn shown(&mut self, id: EntryId, now: Instant) {
        self.due.remove(&id);
        self.last.insert(id, now);
        self.prune(now);
    }

    /// Forgets every row, whose cards are all built anew.
    pub(super) fn clear(&mut self) {
        self.last.clear();
        self.due.clear();
    }

    /// Forgets when rows that wait for nothing were brought up to date long enough ago not to matter.
    fn prune(&mut self, now: Instant) {
        if self.last.len() > 256 {
            let due = &self.due;
            self.last
                .retain(|id, last| due.contains_key(id) || now.duration_since(*last) < 4 * SUBAGENT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{EntryKind, Lane, Thread, ThreadId, Update, UserMessage};

    fn ids(count: usize) -> Vec<EntryId> {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        for _ in 0..count {
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: None,
                at: std::time::UNIX_EPOCH,
                entry: EntryKind::UserMessage(UserMessage::default()),
            });
        }
        thread.entries(&Lane::Main).iter().map(|entry| entry.id).collect()
    }

    /// Feeds `changes` changes of the rows `rows`, one every `gap`, firing the timer when it is due as the main thread
    /// would; how many times a row was brought up to date.
    fn run(rows: &[EntryId], every: Duration, changes: usize, gap: Duration) -> usize {
        let mut pacer = Pacer::default();
        let start = Instant::now();
        let mut timer: Option<Instant> = None;
        let mut brought = 0;
        let mut fire = |pacer: &mut Pacer, timer: &mut Option<Instant>, until: Option<Instant>| {
            while let Some(at) = timer.filter(|at| until.is_none_or(|until| *at <= until)) {
                let (due, next) = pacer.take_due(at);
                brought += due.len();
                *timer = next.map(|after| at + after);
            }
        };
        let mut now_count = 0;
        for n in 0..changes {
            let now = start + gap * u32::try_from(n).unwrap();
            fire(&mut pacer, &mut timer, Some(now));
            match pacer.ask(rows[n % rows.len()], every, Bring::Update, now) {
                Ask::Now => now_count += 1,
                Ask::Later(Some(after)) => timer = Some(timer.map_or(now + after, |at| at.min(now + after))),
                Ask::Later(None) => {}
            }
        }
        fire(&mut pacer, &mut timer, None);
        brought + now_count
    }

    #[test]
    fn a_minute_of_thinking_builds_its_row_a_few_times_a_second_not_at_every_delta() {
        let row = ids(1);
        let deltas = 60_000;
        let brought = run(&row, STREAMING, deltas, Duration::from_millis(1));
        let most = 60_000 / 150 + 2;
        assert!(brought <= most, "{brought} updates for {deltas} deltas");
        assert!(brought >= most - 4, "{brought}: it keeps up while the text streams");
    }

    #[test]
    fn five_busy_subagents_build_their_cards_four_times_a_second_each() {
        let rows = ids(5);
        let brought = run(&rows, SUBAGENT, 10_000, Duration::from_micros(100));
        assert!(brought <= 5 * (1 + 4) + 5, "{brought} builds in one second");
    }

    #[test]
    fn the_last_change_always_shows() {
        let row = ids(1)[0];
        let mut pacer = Pacer::default();
        let start = Instant::now();
        assert_eq!(pacer.ask(row, STREAMING, Bring::Update, start), Ask::Now);
        let late = start + Duration::from_millis(10);
        assert_eq!(
            pacer.ask(row, STREAMING, Bring::Update, late),
            Ask::Later(Some(Duration::from_millis(140)))
        );
        assert_eq!(
            pacer.ask(row, SUBAGENT, Bring::Rebuild, late),
            Ask::Later(None),
            "the timer is out already"
        );
        assert_eq!(pacer.take_due(late), (Vec::new(), Some(Duration::from_millis(140))));
        let due = start + STREAMING;
        assert_eq!(
            pacer.take_due(due),
            (vec![(row, true)], None),
            "built again, as one of the changes asked"
        );
        assert_eq!(
            pacer.ask(row, STREAMING, Bring::Update, due),
            Ask::Later(Some(STREAMING)),
            "it was brought up just now"
        );
        pacer.shown(row, due);
        assert_eq!(
            pacer.take_due(due + STREAMING),
            (Vec::new(), None),
            "a final state shown at once"
        );
    }
}
