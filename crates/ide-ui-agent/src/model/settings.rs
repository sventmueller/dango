//! Model, effort and mode as wanted, asked for and confirmed (E431), and the user's last picks put on a session one
//! setting at a time as its agent offers them (E432).

use std::time::{Duration, Instant};

/// One of the settings a tab picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Setting {
    Model,
    Effort,
    Mode,
}

impl Setting {
    pub(crate) const ALL: [Setting; 3] = [Setting::Model, Setting::Effort, Setting::Mode];
}

/// How long the agent has to confirm a change before the tab shows the value in effect again.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// A change asked of the session and not confirmed yet.
#[derive(Debug, Clone)]
struct Ask {
    /// The value as the session reports it.
    wire: String,
    /// The value as the user's choice keeps it, which differs for Plan+.
    keep: String,
    /// Asked of a running session; otherwise its next start takes it.
    live: bool,
    since: Instant,
    /// The session did not confirm in time: the tab shows the value in effect, a later report may still confirm it.
    unclear: bool,
}

/// The changes asked of the session, by setting.
#[derive(Debug, Default)]
pub(crate) struct Asks([Option<Ask>; 3]);

fn slot(setting: Setting) -> usize {
    setting as usize
}

impl Asks {
    /// Notes that the session was asked to run with `wire`, which the user's choice keeps as `keep`.
    pub(crate) fn ask(&mut self, setting: Setting, wire: &str, keep: &str, live: bool, now: Instant) {
        self.0[slot(setting)] = Some(Ask {
            wire: wire.to_string(),
            keep: keep.to_string(),
            live,
            since: now,
            unclear: false,
        });
    }

    /// The asked changes the session now reports as in effect, as the user's choice keeps them; they are settled.
    pub(crate) fn confirmed(&mut self, reported: impl Fn(Setting) -> Option<String>) -> Vec<(Setting, String)> {
        let mut confirmed = Vec::new();
        for setting in Setting::ALL {
            let entry = &mut self.0[slot(setting)];
            if let Some(ask) = entry.as_ref()
                && reported(setting).as_deref() == Some(ask.wire.as_str())
            {
                confirmed.push((setting, ask.keep.clone()));
                *entry = None;
            }
        }
        confirmed
    }

    /// The session started at `now` with the asks it was not running for as its start arguments: the CLI took model
    /// and effort as given, which it reports by another name; a mode waits for the session to report it.
    pub(crate) fn started(
        &mut self,
        reported: impl Fn(Setting) -> Option<String>,
        now: Instant,
    ) -> Vec<(Setting, String)> {
        let mut confirmed = self.confirmed(&reported);
        for setting in Setting::ALL {
            let entry = &mut self.0[slot(setting)];
            if setting == Setting::Mode {
                if let Some(ask) = entry.as_mut().filter(|ask| !ask.live) {
                    ask.live = true;
                    ask.since = now;
                }
            } else if let Some(ask) = entry.take_if(|ask| !ask.live) {
                confirmed.push((setting, ask.keep));
            }
        }
        confirmed
    }

    /// The session refused the change of `setting`.
    pub(crate) fn refused(&mut self, setting: Setting) {
        self.0[slot(setting)] = None;
    }

    /// Marks the changes the session left unanswered longer than [`ANSWER_WITHIN`] by `now` as unclear; whether one
    /// became so.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let mut expired = false;
        for ask in self.0.iter_mut().flatten() {
            if ask.live && !ask.unclear && now.duration_since(ask.since) >= ANSWER_WITHIN {
                ask.unclear = true;
                expired = true;
            }
        }
        expired
    }

    /// A new session starts, which takes every asked change as a start argument.
    pub(crate) fn restarting(&mut self) {
        for ask in self.0.iter_mut().flatten() {
            ask.live = false;
            ask.unclear = false;
        }
    }

    /// The change of `setting` that is on its way to the running session, as the user's choice keeps it.
    pub(crate) fn waiting(&self, setting: Setting) -> Option<&str> {
        self.0[slot(setting)]
            .as_ref()
            .filter(|ask| ask.live && !ask.unclear)
            .map(|ask| ask.keep.as_str())
    }
}

/// How many times a session is offered a pick of the user that it did not take.
pub(crate) const TRIES: u8 = 3;

/// Which of the user's last picks still go onto the session, by setting (E432).
#[derive(Debug, Default)]
pub(crate) struct Applying([Option<u8>; 3]);

impl Applying {
    /// The settings whose pick still goes onto the session.
    pub(crate) fn open(&self) -> Vec<Setting> {
        Setting::ALL
            .into_iter()
            .filter(|setting| self.0[slot(*setting)].is_none_or(|tries| tries < TRIES))
            .collect()
    }

    /// The session runs with the pick of `setting`, or the user picked it anew, which wins over the last pick.
    pub(crate) fn done(&mut self, setting: Setting) {
        self.0[slot(setting)] = Some(TRIES);
    }

    /// Putting the pick of `setting` on the session failed; it is tried again up to [`TRIES`] times.
    pub(crate) fn failed(&mut self, setting: Setting) {
        let tries = self.0[slot(setting)].get_or_insert(0);
        *tries = tries.saturating_add(1);
    }

    /// A new session starts, which is offered every pick again.
    pub(crate) fn restart(&mut self) {
        *self = Applying::default();
    }
}

/// The value of `setting` that `thread` reports as in effect, as the composer's modes name a mode.
fn reported(thread: &ide_thread::Thread, setting: Setting) -> Option<String> {
    match setting {
        Setting::Model => thread.model().map(str::to_string),
        // No effort is the provider's own, which the own agent's menu offers as an empty one.
        Setting::Effort => Some(thread.effort().unwrap_or_default().to_string()),
        Setting::Mode => thread
            .mode()
            .map(|mode| if mode == "manual" { "default" } else { mode }.to_string()),
    }
}

impl super::State {
    /// Notes that the session was asked to run with `wire` for `setting`, which the user's choice keeps as `keep`;
    /// a session not running yet takes it as a start argument.
    pub(crate) fn ask(&mut self, setting: Setting, wire: &str, keep: &str, now: Instant) {
        let live = self.run.source.is_live();
        self.asks.ask(setting, wire, keep, live, now);
    }

    /// The asked changes the thread now reports as in effect, for the user's choice to keep them (E431).
    pub(crate) fn take_confirmed(&mut self) -> Vec<(Setting, String)> {
        let thread = self.thread.clone();
        let mut confirmed = std::mem::take(&mut self.confirmed);
        confirmed.extend(self.asks.confirmed(|setting| reported(&thread, setting)));
        confirmed
    }

    /// The session just said what it offers: the asked changes it started with are confirmed, for
    /// [`super::State::take_confirmed`] to hand on.
    pub(crate) fn session_started(&mut self) {
        let thread = self.thread.clone();
        let started = self.asks.started(|setting| reported(&thread, setting), Instant::now());
        self.confirmed.extend(started);
    }

    /// The session refused the change of `setting`; the tab shows the value in effect.
    pub(crate) fn refuse(&mut self, setting: Setting) {
        self.asks.refused(setting);
    }

    /// Takes every asked change as confirmed, for a recording that answers no control request.
    #[cfg(feature = "selftest")]
    pub(crate) fn confirm_asked(&mut self) {
        let asked = self.asks.0.iter_mut().zip(Setting::ALL);
        let taken: Vec<_> = asked
            .filter_map(|(entry, setting)| entry.take().map(|ask| (setting, ask.keep)))
            .collect();
        self.confirmed.extend(taken);
    }

    /// Whether a change of mode is on its way to the running session, not confirmed yet.
    pub(crate) fn mode_waiting(&self) -> bool {
        self.asks.waiting(Setting::Mode).is_some()
    }

    /// Stops showing the changes left unanswered too long by `now`; whether one was.
    pub(crate) fn expire_asks(&mut self, now: Instant) -> bool {
        self.asks.expire(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: Setting) -> Option<String> {
        None
    }

    #[test]
    fn a_change_is_settled_only_when_the_session_reports_it() {
        let now = Instant::now();
        let mut asks = Asks::default();
        asks.ask(Setting::Mode, "plan", "planPlus", true, now);
        assert_eq!(asks.waiting(Setting::Mode), Some("planPlus"));
        assert!(asks.confirmed(none).is_empty());
        let reported = |s| (s == Setting::Mode).then(|| "plan".to_string());
        assert_eq!(asks.confirmed(reported), vec![(Setting::Mode, "planPlus".to_string())]);
        assert_eq!(asks.waiting(Setting::Mode), None);
        assert!(asks.confirmed(reported).is_empty(), "it is confirmed once");
    }

    #[test]
    fn an_unanswered_change_stops_showing_but_a_late_report_still_confirms_it() {
        let now = Instant::now();
        let mut asks = Asks::default();
        asks.ask(Setting::Model, "opus", "opus", true, now);
        assert!(!asks.expire(now + ANSWER_WITHIN / 2));
        assert!(asks.expire(now + ANSWER_WITHIN));
        assert!(!asks.expire(now + ANSWER_WITHIN * 2), "it expires once");
        assert_eq!(asks.waiting(Setting::Model), None);
        let reported = |s| (s == Setting::Model).then(|| "opus".to_string());
        assert_eq!(asks.confirmed(reported), vec![(Setting::Model, "opus".to_string())]);
    }

    #[test]
    fn a_refused_change_is_dropped() {
        let mut asks = Asks::default();
        asks.ask(Setting::Effort, "high", "high", true, Instant::now());
        asks.refused(Setting::Effort);
        assert_eq!(asks.waiting(Setting::Effort), None);
        assert!(asks.started(none, Instant::now()).is_empty());
    }

    #[test]
    fn a_start_confirms_its_arguments_but_a_mode_only_as_reported() {
        let mut asks = Asks::default();
        let now = Instant::now();
        asks.ask(Setting::Model, "opus", "opus", true, now);
        asks.ask(Setting::Effort, "high", "high", false, now);
        asks.ask(Setting::Mode, "auto", "auto", false, now);
        asks.restarting();
        let confirmed = asks.started(none, now);
        assert_eq!(
            confirmed,
            vec![
                (Setting::Model, "opus".to_string()),
                (Setting::Effort, "high".to_string())
            ]
        );
        assert_eq!(
            asks.waiting(Setting::Mode),
            Some("auto"),
            "the mode waits for the session's report"
        );
        let reported = |s| (s == Setting::Mode).then(|| "auto".to_string());
        assert_eq!(asks.confirmed(reported), vec![(Setting::Mode, "auto".to_string())]);
    }

    #[test]
    fn a_pick_is_tried_again_until_it_holds_or_the_user_picks() {
        let mut applying = Applying::default();
        assert_eq!(applying.open(), Setting::ALL);
        applying.failed(Setting::Model);
        applying.done(Setting::Mode);
        assert_eq!(applying.open(), [Setting::Model, Setting::Effort]);
        for _ in 1..TRIES {
            applying.failed(Setting::Model);
        }
        assert_eq!(applying.open(), [Setting::Effort], "a pick is not tried forever");
        applying.restart();
        assert_eq!(applying.open(), Setting::ALL);
    }
}
