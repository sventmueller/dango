//! A terminal's last lines where nothing streams: what shows of them, when they are looked for again, and the keys
//! and texts that go there as commands.

use std::time::{Duration, Instant};

use ide_companion::{Action, Detail, MOST_KEYS, TextTail, TypedKey};
use splat_i18n::t;

use super::fold::folded;
use super::frames::Front;
use super::keys::BarKey;

/// How often the live record is read while a program runs.
const LIVE: Duration = Duration::from_secs(1);
/// How often the lines are fetched by command, which keeps the Mac writing the record: half of
/// [`ide_companion::LIVE_WATCH_MS`].
const RENEW: Duration = Duration::from_secs(10);
/// The same while no record came, as an older Mac writes none.
const FOLLOW: Duration = Duration::from_secs(3);

/// How the lines are looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// By command.
    Fetch,
    /// In the live record.
    Read,
}

#[derive(Debug, Default)]
pub(super) struct Lines {
    lines: Vec<String>,
    /// The program they name as running.
    running: Option<String>,
    /// When they were last fetched by command.
    fetched: Option<Instant>,
    /// When the live record last shown was written, in milliseconds since 1970; zero before one.
    live_at: f64,
    /// Counts the looks, so only the newest schedules the next one.
    round: u64,
    /// The keys pressed since the last command left, and whether one is under way.
    keys: Vec<TypedKey>,
    sending: bool,
}

impl Lines {
    /// Begins a new look, which ends the one before; its number.
    pub(super) fn begin(&mut self) -> u64 {
        self.round += 1;
        self.round
    }

    /// Ends the look under way.
    pub(super) fn stop(&mut self) {
        self.round += 1;
    }

    /// Whether look `round` is the newest.
    pub(super) fn is_current(&self, round: u64) -> bool {
        self.round == round
    }

    /// Begins a look by command at `now`; its number.
    pub(super) fn fetch(&mut self, now: Instant) -> u64 {
        self.fetched = Some(now);
        self.begin()
    }

    /// The pause before the next look.
    pub(super) fn pause(&self) -> Duration {
        if self.running.is_none() { FOLLOW } else { LIVE }
    }

    /// How to look at `now`.
    pub(super) fn next(&self, now: Instant) -> Look {
        let every = if self.live_at > 0.0 || self.running.is_none() {
            RENEW
        } else {
            FOLLOW
        };
        match self.fetched {
            Some(at) if now.duration_since(at) < every => Look::Read,
            _ => Look::Fetch,
        }
    }

    /// Takes in the lines that came; what runs in front of them.
    pub(super) fn take(&mut self, tail: TextTail) -> Front {
        let front = Front::of_running(tail.running.as_deref());
        self.running = tail.running;
        self.lines = match tail.reason {
            Some(reason) => vec![reason],
            None if tail.lines.is_empty() => vec![t("Noch keine Ausgabe.").to_owned()],
            None => tail.lines,
        };
        front
    }

    /// Takes in the live record `found`, unless it is the one shown already or an older one.
    pub(super) fn heard(&mut self, found: Option<(f64, Detail)>) -> Option<Front> {
        match found {
            Some((at, Detail::Text(tail))) if at > self.live_at => {
                self.live_at = at;
                Some(self.take(tail))
            }
            _ => None,
        }
    }

    /// The lines folded to `columns`; `None` until some came, so what streamed last stays.
    pub(super) fn folded(&self, columns: u16) -> Option<Vec<String>> {
        (!self.lines.is_empty()).then(|| folded(&self.lines, usize::from(columns)))
    }

    /// Notes `key` for the next command; `false` where it has no name as one or too many wait.
    pub(super) fn press(&mut self, key: BarKey) -> bool {
        match key.named() {
            Some(key) if self.keys.len() < MOST_KEYS => {
                self.keys.push(key);
                true
            }
            _ => false,
        }
    }

    /// The command with the keys pressed at terminal `session` since the last one, once that was answered.
    pub(super) fn send(&mut self, session: &str) -> Option<Action> {
        if self.sending || self.keys.is_empty() {
            return None;
        }
        self.sending = true;
        Some(Action::TypeKeys {
            session: session.to_owned(),
            keys: std::mem::take(&mut self.keys),
            running: self.running.clone(),
        })
    }

    /// The command with the keys was answered; where it was not `done`, those pressed after it are dropped too, as
    /// they were meant for what it would have brought.
    pub(super) fn sent(&mut self, done: bool) {
        self.sending = false;
        if !done {
            self.keys.clear();
        }
    }

    /// The command that types `text` at terminal `session` with Enter; an older Mac, which takes no keys, knows only
    /// that for a line.
    pub(super) fn text(&self, session: &str, text: String, takes_keys: bool) -> Action {
        let (session, running) = (session.to_owned(), self.running.clone());
        if takes_keys {
            Action::TypeText {
                session,
                text,
                enter: true,
                running,
            }
        } else {
            Action::TypeLine { session, text, running }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::frames::Program;
    use super::*;

    fn tail(lines: &[&str], running: Option<&str>) -> TextTail {
        TextTail {
            title: "zsh".into(),
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            truncated: false,
            running: running.map(str::to_owned),
            reason: None,
            session: None,
        }
    }

    #[test]
    fn what_streamed_last_stays_until_lines_came_and_an_empty_terminal_says_so() {
        let mut lines = Lines::default();
        assert_eq!(lines.folded(40), None);
        assert_eq!(lines.take(tail(&[], None)).program, Program::Shell);
        assert_eq!(lines.folded(40), Some(vec![t("Noch keine Ausgabe.").to_owned()]));
        assert_eq!(
            lines.take(tail(&["$ make", "ok"], Some("claude"))).program,
            Program::Agent
        );
        assert_eq!(lines.folded(40), Some(vec!["$ make".to_owned(), "ok".to_owned()]));
        let mut gone = tail(&["$ make"], None);
        gone.reason = Some("Beendet".into());
        lines.take(gone);
        assert_eq!(lines.folded(40), Some(vec!["Beendet".to_owned()]));
    }

    #[test]
    fn only_the_newest_look_counts() {
        let mut lines = Lines::default();
        let first = lines.begin();
        let second = lines.fetch(Instant::now());
        assert!(!lines.is_current(first) && lines.is_current(second));
        lines.stop();
        assert!(!lines.is_current(second));
    }

    #[test]
    fn the_record_is_read_between_two_fetches_which_are_rare_once_one_came() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut lines = Lines::default();
        assert_eq!((lines.next(start), lines.pause()), (Look::Fetch, FOLLOW));
        lines.fetch(start);
        assert_eq!(lines.next(after(9)), Look::Read, "nothing runs");
        assert_eq!(lines.next(after(10)), Look::Fetch);

        lines.take(tail(&["…"], Some("make")));
        assert_eq!(lines.pause(), LIVE);
        assert_eq!(lines.next(after(2)), Look::Read);
        assert_eq!(lines.next(after(3)), Look::Fetch, "an older Mac writes no record");
        assert!(
            lines
                .heard(Some((5.0, Detail::Text(tail(&["a"], Some("make"))))))
                .is_some()
        );
        assert_eq!(lines.next(after(9)), Look::Read);
        assert_eq!(lines.next(after(10)), Look::Fetch);
    }

    #[test]
    fn a_record_that_is_older_missing_or_of_another_kind_changes_nothing() {
        let mut lines = Lines::default();
        assert!(lines.heard(Some((5.0, Detail::Text(tail(&["new"], None))))).is_some());
        assert!(lines.heard(Some((5.0, Detail::Text(tail(&["same"], None))))).is_none());
        assert!(lines.heard(Some((4.0, Detail::Text(tail(&["old"], None))))).is_none());
        assert!(lines.heard(Some((9.0, Detail::Busy(Vec::new())))).is_none());
        assert!(lines.heard(None).is_none());
        assert_eq!(lines.folded(40), Some(vec!["new".to_owned()]));
    }

    #[test]
    fn keys_go_in_order_one_command_at_a_time_and_none_twice() {
        let mut lines = Lines::default();
        lines.take(tail(&["?"], Some("claude")));
        assert_eq!(lines.send("t1"), None);
        assert!(lines.press(BarKey::Down));
        assert!(!lines.press(BarKey::Char('|')), "it has no name as a command");
        let keys = |keys: &[TypedKey]| {
            Some(Action::TypeKeys {
                session: "t1".into(),
                keys: keys.to_vec(),
                running: Some("claude".into()),
            })
        };
        assert_eq!(lines.send("t1"), keys(&[TypedKey::Down]));
        lines.press(BarKey::Up);
        lines.press(BarKey::Enter);
        assert_eq!(lines.send("t1"), None, "the first is under way");
        lines.sent(true);
        assert_eq!(lines.send("t1"), keys(&[TypedKey::Up, TypedKey::Enter]));
        lines.press(BarKey::Enter);
        lines.sent(false);
        assert_eq!(
            lines.send("t1"),
            None,
            "an Enter after a refused key could confirm something else"
        );
    }

    #[test]
    fn no_more_keys_wait_than_a_command_takes() {
        let mut lines = Lines::default();
        for _ in 0..MOST_KEYS {
            assert!(lines.press(BarKey::Down));
        }
        assert!(!lines.press(BarKey::Down));
    }

    #[test]
    fn a_text_goes_with_enter_to_a_mac_that_takes_keys_and_as_a_line_to_an_older_one() {
        let mut lines = Lines::default();
        lines.take(tail(&["$"], Some("psql")));
        assert_eq!(
            lines.text("t1", "select 1;".into(), true),
            Action::TypeText {
                session: "t1".into(),
                text: "select 1;".into(),
                enter: true,
                running: Some("psql".into()),
            }
        );
        assert_eq!(
            lines.text("t1", "select 1;".into(), false),
            Action::TypeLine {
                session: "t1".into(),
                text: "select 1;".into(),
                running: Some("psql".into()),
            }
        );
    }
}
