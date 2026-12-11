//! Who looks at this Mac's agent threads (E276, E277): the iPhones whose presence records are fresh and the sessions
//! each says it shows with `Watch`. A phone that never sent `Watch` is of a version before it and gets every thread, as
//! before, while it is in front.

use std::collections::{HashMap, HashSet};

use ide_companion::{Action, Command, HERE_LIFETIME_MS, WATCH_LIFETIME_MS};

/// Which threads to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Want {
    /// None: no iPhone is in front.
    Nothing,
    /// Every thread, for an iPhone that does not send `Watch`.
    All,
    /// Only these sessions.
    Only(HashSet<String>),
}

impl Want {
    pub(crate) fn includes(&self, session: &str) -> bool {
        match self {
            Want::Nothing => false,
            Want::All => true,
            Want::Only(sessions) => sessions.contains(session),
        }
    }
}

/// The iPhones by presence record.
#[derive(Debug, Default)]
pub(crate) struct Viewers {
    phones: HashMap<String, Phone>,
}

#[derive(Debug, Default)]
struct Phone {
    /// When it was last in front, in milliseconds since 1970.
    seen: f64,
    /// It sent `Watch` at least once.
    watches: bool,
    /// When it sent the newest `Watch`, by its own clock, which only orders its watches.
    watch_sent: f64,
    /// When this Mac first read that `Watch`, by its own clock, which the watch's lifetime counts from, so that an
    /// iPhone's clock running behind does not end its watches early.
    watch_read: f64,
    /// The sessions of this Mac that `Watch` named.
    sessions: Vec<String>,
}

impl Viewers {
    /// Takes in presence record `record`, seen at `seen` and carrying `hinted`, read at `now` by the Mac whose ids start
    /// with `prefix`; true when what to write may have changed.
    pub(crate) fn take(&mut self, record: &str, seen: Option<f64>, hinted: &[Command], prefix: &str, now: f64) -> bool {
        let phone = self.phones.entry(record.to_owned()).or_default();
        let before = (phone.seen, phone.watches, phone.watch_sent);
        if let Some(seen) = seen {
            phone.seen = phone.seen.max(seen);
        }
        let newest = (hinted.iter())
            .filter_map(|command| match &command.action {
                Action::Watch { sessions } => Some((command.sent, sessions)),
                _ => None,
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((sent, sessions)) = newest {
            phone.watches = true;
            if sent > phone.watch_sent {
                phone.watch_sent = sent;
                phone.watch_read = now;
                let own = format!("{prefix}-");
                phone.sessions = sessions.iter().filter(|s| s.starts_with(&own)).cloned().collect();
            }
        }
        before != (phone.seen, phone.watches, phone.watch_sent)
    }

    /// Forgets the presence records not among `records`, as the last query listed them.
    pub(crate) fn keep_only(&mut self, records: &[String]) {
        self.phones.retain(|record, _| records.contains(record));
    }

    /// What to write at `now`.
    pub(crate) fn want(&self, now: f64) -> Want {
        let mut sessions = HashSet::new();
        for phone in self.phones.values() {
            let present = now - phone.seen < HERE_LIFETIME_MS;
            if !phone.watches {
                if present {
                    return Want::All;
                }
                continue;
            }
            if now - phone.watch_read < WATCH_LIFETIME_MS {
                sessions.extend(phone.sessions.iter().cloned());
            }
        }
        if sessions.is_empty() {
            Want::Nothing
        } else {
            Want::Only(sessions)
        }
    }
}

/// Whether `command` only says what an iPhone watches, which is never carried out.
pub(crate) fn is_watch(command: &Command) -> bool {
    matches!(command.action, Action::Watch { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(sent: f64, sessions: &[&str]) -> Command {
        Command {
            id: format!("w{sent}"),
            sent,
            action: Action::Watch {
                sessions: sessions.iter().map(|s| (*s).to_owned()).collect(),
            },
        }
    }

    #[test]
    fn nobody_in_front_wants_nothing() {
        let mut viewers = Viewers::default();
        assert_eq!(viewers.want(1_000.0), Want::Nothing);
        viewers.take("here-a", Some(0.0), &[], "m", 0.0);
        assert_eq!(viewers.want(HERE_LIFETIME_MS + 1.0), Want::Nothing);
    }

    #[test]
    fn a_phone_before_watch_gets_every_thread_while_in_front() {
        let mut viewers = Viewers::default();
        viewers.take("here-old", Some(1_000.0), &[], "m", 1_000.0);
        assert_eq!(viewers.want(2_000.0), Want::All);
        assert!(viewers.want(2_000.0).includes("m-1.2-3"));
    }

    #[test]
    fn a_watching_phone_gets_only_its_sessions_of_this_mac_until_the_watch_runs_out() {
        let mut viewers = Viewers::default();
        let changed = viewers.take(
            "here-new",
            Some(1_000.0),
            &[watch(1_000.0, &["m-1.2-3", "x-1.2-4"])],
            "m",
            1_000.0,
        );
        assert!(changed);
        let want = viewers.want(2_000.0);
        assert!(want.includes("m-1.2-3"));
        assert!(!want.includes("x-1.2-4"));
        assert!(!want.includes("m-1.2-5"));
        assert_eq!(viewers.want(1_000.0 + WATCH_LIFETIME_MS + 1.0), Want::Nothing);
    }

    #[test]
    fn an_older_watch_does_not_replace_a_newer_one() {
        let mut viewers = Viewers::default();
        viewers.take("here-new", None, &[watch(5_000.0, &["m-a"])], "m", 5_000.0);
        assert!(!viewers.take("here-new", None, &[watch(4_000.0, &["m-b"])], "m", 5_000.0));
        assert!(viewers.want(6_000.0).includes("m-a"));
    }

    #[test]
    fn a_watch_lasts_by_the_macs_clock_however_far_the_iphones_runs_behind() {
        let mut viewers = Viewers::default();
        let behind = 5.0 * 60.0 * 1000.0;
        viewers.take(
            "here-new",
            None,
            &[watch(1_000_000_000.0 - behind, &["m-a"])],
            "m",
            1_000_000_000.0,
        );
        assert!(viewers.want(1_000_000_000.0 + WATCH_LIFETIME_MS - 1.0).includes("m-a"));
        assert_eq!(viewers.want(1_000_000_000.0 + WATCH_LIFETIME_MS + 1.0), Want::Nothing);
    }

    #[test]
    fn a_phone_gone_from_the_query_is_forgotten() {
        let mut viewers = Viewers::default();
        viewers.take("here-old", Some(1_000.0), &[], "m", 1_000.0);
        viewers.keep_only(&[]);
        assert_eq!(viewers.want(2_000.0), Want::Nothing);
    }
}
