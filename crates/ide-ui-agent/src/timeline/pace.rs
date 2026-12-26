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
    /// It is brought up to date later; the timer given, if any, has to be started.
    Later(Option<Timer>),
}

/// A timer to start, which hands its number to [`Pacer::take_due`] as it fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timer {
    pub(super) number: u64,
    pub(super) after: Duration,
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
    /// The number of the timer that counts and when it fires; those started before it do nothing.
    armed: Option<(u64, Instant)>,
    timers: u64,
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
        if self.armed.is_some_and(|(_, armed)| armed <= at) {
            return Ask::Later(None);
        }
        Ask::Later(Some(self.arm(at, now)))
    }

    /// Has a new timer fire at `at` in place of the one that is out.
    fn arm(&mut self, at: Instant, now: Instant) -> Timer {
        self.timers += 1;
        self.armed = Some((self.timers, at));
        Timer {
            number: self.timers,
            after: at.saturating_duration_since(now),
        }
    }

    /// The rows due at `now` as the timer `number` fires, which count as brought up to date then, each with whether
    /// its card has to be built again; and the timer to start next. Nothing for a timer another one took the place of.
    pub(super) fn take_due(&mut self, number: u64, now: Instant) -> (Vec<(EntryId, bool)>, Option<Timer>) {
        if self.armed.is_none_or(|(armed, _)| armed != number) {
            return (Vec::new(), None);
        }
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
        self.armed = None;
        let next = self.due.values().map(|(at, _)| *at).min();
        (due, next.map(|at| self.arm(at, now)))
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

    /// The timers that are out, none of which can be called back, as on the main queue.
    #[derive(Default)]
    struct Timers {
        out: Vec<(Instant, u64)>,
        /// How many of those that fired started another one.
        went_on: usize,
        fired: usize,
    }

    impl Timers {
        fn start(&mut self, timer: Option<Timer>, now: Instant) {
            self.out.extend(timer.map(|timer| (now + timer.after, timer.number)));
        }

        /// Fires those due until `until`, or all until none is out, in their order; the rows they brought up to date.
        fn fire(&mut self, pacer: &mut Pacer, until: Option<Instant>) -> Vec<EntryId> {
            let mut brought = Vec::new();
            while let Some((at, number)) = self.out.iter().copied().min()
                && until.is_none_or(|until| at <= until)
            {
                self.out.retain(|timer| *timer != (at, number));
                let (due, next) = pacer.take_due(number, at);
                self.fired += 1;
                self.went_on += usize::from(next.is_some());
                brought.extend(due.into_iter().map(|(id, _)| id));
                self.start(next, at);
            }
            brought
        }
    }

    /// Feeds `changes` changes of the rows `rows`, one every `gap`, firing the timers when they are due as the main
    /// thread would; how many times a row was brought up to date.
    fn run(rows: &[EntryId], every: Duration, changes: usize, gap: Duration) -> usize {
        let (mut pacer, mut timers) = (Pacer::default(), Timers::default());
        let start = Instant::now();
        let mut brought = 0;
        for n in 0..changes {
            let now = start + gap * u32::try_from(n).unwrap();
            brought += timers.fire(&mut pacer, Some(now)).len();
            match pacer.ask(rows[n % rows.len()], every, Bring::Update, now) {
                Ask::Now => brought += 1,
                Ask::Later(timer) => timers.start(timer, now),
            }
        }
        brought + timers.fire(&mut pacer, None).len()
    }

    #[test]
    fn a_timer_another_one_took_the_place_of_brings_nothing_and_starts_none() {
        let rows = ids(2);
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        let later = |ask: Ask| match ask {
            Ask::Later(Some(timer)) => timer,
            other => panic!("{other:?} instead of a timer"),
        };
        assert_eq!(pacer.ask(rows[0], SUBAGENT, Bring::Rebuild, start), Ask::Now);
        assert_eq!(pacer.ask(rows[1], STREAMING, Bring::Update, start), Ask::Now);
        let slow = later(pacer.ask(rows[0], SUBAGENT, Bring::Rebuild, start));
        let fast = later(pacer.ask(rows[1], STREAMING, Bring::Update, start));
        assert_eq!((slow.after, fast.after), (SUBAGENT, STREAMING));
        let (due, next) = pacer.take_due(fast.number, start + STREAMING);
        assert_eq!(due, [(rows[1], false)]);
        let next = next.unwrap();
        assert_eq!(next.after, SUBAGENT.checked_sub(STREAMING).unwrap());
        assert_eq!(pacer.take_due(slow.number, start + SUBAGENT), (Vec::new(), None));
        assert_eq!(
            pacer.take_due(next.number, start + SUBAGENT),
            (vec![(rows[0], true)], None),
            "the row still has the timer that counts"
        );
    }

    #[test]
    fn rows_of_both_paces_share_one_timer_and_none_is_left_waiting() {
        let rows = ids(6);
        let (mut pacer, mut timers) = (Pacer::default(), Timers::default());
        let start = Instant::now();
        let mut waiting = std::collections::HashSet::new();
        for n in 0..6_000_u32 {
            let now = start + Duration::from_millis(5) * n;
            for id in timers.fire(&mut pacer, Some(now)) {
                waiting.remove(&id);
            }
            let row = n as usize % rows.len();
            let every = if row == 0 { STREAMING } else { SUBAGENT };
            match pacer.ask(rows[row], every, Bring::Update, now) {
                Ask::Now => {
                    waiting.remove(&rows[row]);
                }
                Ask::Later(timer) => {
                    waiting.insert(rows[row]);
                    timers.start(timer, now);
                }
            }
            if n % 500 == 499 {
                pacer.shown(rows[row], now);
                waiting.remove(&rows[row]);
            }
            if n % 1_700 == 1_699 {
                pacer.clear();
                waiting.clear();
            }
            let counts = timers
                .out
                .iter()
                .filter(|(_, number)| pacer.armed.is_some_and(|(armed, _)| armed == *number));
            assert_eq!(
                counts.count(),
                usize::from(pacer.armed.is_some()),
                "the timer that counts is out"
            );
            assert!(
                waiting.is_empty() || pacer.armed.is_some(),
                "a row waits without a timer"
            );
        }
        // Each firing that goes on brought a row, and six rows come up at most 7 + 5 * 4 times a second.
        assert!(
            timers.went_on <= 30 * 27 + 20,
            "{} of {} timers went on",
            timers.went_on,
            timers.fired
        );
        for id in timers.fire(&mut pacer, None) {
            waiting.remove(&id);
        }
        assert!(waiting.is_empty(), "every row that changed shows its last state");
        assert_eq!(pacer.armed, None);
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
        let timer = |number, after| Timer { number, after };
        assert_eq!(pacer.ask(row, STREAMING, Bring::Update, start), Ask::Now);
        let late = start + Duration::from_millis(10);
        let rest = Duration::from_millis(140);
        assert_eq!(
            pacer.ask(row, STREAMING, Bring::Update, late),
            Ask::Later(Some(timer(1, rest)))
        );
        assert_eq!(
            pacer.ask(row, SUBAGENT, Bring::Rebuild, late),
            Ask::Later(None),
            "the timer is out already"
        );
        assert_eq!(
            pacer.take_due(1, late),
            (Vec::new(), Some(timer(2, rest))),
            "a timer that fires early goes on"
        );
        let due = start + STREAMING;
        assert_eq!(
            pacer.take_due(2, due),
            (vec![(row, true)], None),
            "built again, as one of the changes asked"
        );
        assert_eq!(
            pacer.ask(row, STREAMING, Bring::Update, due),
            Ask::Later(Some(timer(3, STREAMING))),
            "it was brought up just now"
        );
        pacer.shown(row, due);
        assert_eq!(
            pacer.take_due(3, due + STREAMING),
            (Vec::new(), None),
            "a final state shown at once"
        );
    }
}
