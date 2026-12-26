//! Which agent threads this iPhone shows and what its presence record says about them: the Macs keep writing only
//! the threads an iPhone watches (E277).

use ide_companion::WATCH_MOST;

/// How often the app tells the Macs it is still in front while it watches no thread, in milliseconds.
pub(crate) const PRESENCE_MS: f64 = 60_000.0;

/// What the presence record is to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Presence {
    /// Only that the app is in front.
    Here,
    /// That, and which sessions it shows.
    Watch(Vec<String>),
}

/// The thread screens on screen and what the presence record last said.
#[derive(Debug, Default)]
pub(crate) struct Watching {
    /// The sessions shown, the one shown last first.
    shown: Vec<String>,
    /// The sessions read without their screen, once per read under way.
    asked: Vec<String>,
    /// The sessions the last `Watch` named.
    sent: Vec<String>,
    /// When the presence record was last written, in milliseconds since 1970.
    written: Option<f64>,
}

impl Watching {
    /// Notes that the thread of session `session` came on screen, or left it when not `on`.
    pub(crate) fn shown(&mut self, session: &str, on: bool) {
        self.shown.retain(|shown| shown != session);
        if on {
            self.shown.insert(0, session.to_owned());
        }
    }

    /// Notes that something reads the thread of session `session` without its screen, or has read it when not `on`.
    pub(crate) fn asked(&mut self, session: &str, on: bool) {
        if on {
            self.asked.push(session.to_owned());
        } else if let Some(at) = self.asked.iter().position(|asked| asked == session) {
            self.asked.remove(at);
        }
    }

    /// Whether the last `Watch` named session `session`.
    pub(crate) fn watches(&self, session: &str) -> bool {
        self.sent.iter().any(|sent| sent == session)
    }

    /// The sessions to watch: those read now and those shown last, at most [`WATCH_MOST`].
    pub(crate) fn sessions(&self) -> Vec<String> {
        let mut sessions: Vec<String> = Vec::new();
        for session in self.asked.iter().chain(&self.shown) {
            if sessions.len() < WATCH_MOST && !sessions.contains(session) {
                sessions.push(session.clone());
            }
        }
        sessions
    }

    /// The app came to the front, where the next tick writes the presence at once.
    pub(crate) fn front(&mut self) {
        self.written = None;
    }

    /// What the periodic write at `now` says, `None` when nothing is due; `watch` tells whether every Mac takes
    /// `Watch`. While a thread shows every tick renews the watch, otherwise the plain presence is due every
    /// [`PRESENCE_MS`].
    pub(crate) fn tick(&mut self, now: f64, watch: bool) -> Option<Presence> {
        let sessions = self.sessions();
        if watch && !(sessions.is_empty() && self.sent.is_empty()) {
            return Some(self.watch(now, sessions));
        }
        if self.written.is_some_and(|written| now - written < PRESENCE_MS) {
            return None;
        }
        self.written = Some(now);
        Some(Presence::Here)
    }

    /// What the write after a thread came on screen or left it says, `None` when the watched sessions stayed the same.
    pub(crate) fn changed(&mut self, now: f64, watch: bool) -> Option<Presence> {
        let sessions = self.sessions();
        (watch && sessions != self.sent).then(|| self.watch(now, sessions))
    }

    fn watch(&mut self, now: f64, sessions: Vec<String>) -> Presence {
        self.written = Some(now);
        self.sent.clone_from(&sessions);
        Presence::Watch(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(sessions: &[&str]) -> Option<Presence> {
        Some(Presence::Watch(sessions.iter().map(|s| (*s).to_owned()).collect()))
    }

    #[test]
    fn the_sessions_shown_last_are_watched_first() {
        let mut watching = Watching::default();
        for session in ["a", "b", "c"] {
            watching.shown(session, true);
        }
        assert_eq!(watching.sessions(), ["c", "b"]);
        watching.shown("a", true);
        assert_eq!(watching.sessions(), ["a", "c"]);
        watching.shown("a", false);
        assert_eq!(watching.sessions(), ["c", "b"]);
    }

    #[test]
    fn a_thread_read_without_its_screen_is_watched_until_the_read_ended() {
        let mut watching = Watching::default();
        watching.shown("a", true);
        watching.shown("b", true);
        watching.asked("c", true);
        watching.asked("b", true);
        assert_eq!(watching.changed(0.0, true), watch(&["c", "b"]));
        assert!(watching.watches("c") && !watching.watches("a"));
        watching.asked("c", false);
        watching.asked("b", false);
        assert_eq!(
            watching.changed(1.0, true),
            watch(&["b", "a"]),
            "its screen still shows"
        );
    }

    #[test]
    fn without_a_thread_the_presence_is_written_every_minute() {
        let mut watching = Watching::default();
        assert_eq!(watching.tick(0.0, true), Some(Presence::Here));
        assert_eq!(watching.tick(10_000.0, true), None);
        assert_eq!(watching.tick(PRESENCE_MS, true), Some(Presence::Here));
        watching.front();
        assert_eq!(watching.tick(PRESENCE_MS + 1.0, true), Some(Presence::Here));
    }

    #[test]
    fn a_thread_on_screen_renews_its_watch_on_every_tick() {
        let mut watching = Watching::default();
        watching.shown("a", true);
        assert_eq!(watching.changed(0.0, true), watch(&["a"]));
        assert_eq!(watching.changed(1.0, true), None);
        assert_eq!(watching.tick(10_000.0, true), watch(&["a"]));
        watching.shown("a", false);
        assert_eq!(watching.changed(11_000.0, true), watch(&[]));
        assert_eq!(watching.tick(20_000.0, true), None);
        assert_eq!(watching.tick(71_000.0, true), Some(Presence::Here));
    }

    #[test]
    fn macs_that_do_not_take_watch_hear_only_the_presence() {
        let mut watching = Watching::default();
        watching.shown("a", true);
        assert_eq!(watching.changed(0.0, false), None);
        assert_eq!(watching.tick(0.0, false), Some(Presence::Here));
        assert_eq!(watching.tick(10_000.0, false), None);
    }
}
