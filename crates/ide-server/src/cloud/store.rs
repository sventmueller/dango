//! What the bridge needs of iCloud, which the server app on a Mac gives it over its own CloudKit container (stage 5).

use std::time::Duration;

use ide_cloud::{Fields, Priority, Value};

/// The private database of the container `iCloud.app.dango`, as the bridge reads and writes it, one blocking request
/// at a time from the bridge's thread.
pub trait Store: Send + 'static {
    /// Whether requests can go out: an iCloud account signed in.
    fn ready(&self) -> bool;
    /// Every record of type `kind`, with its fields `keys`.
    fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error>;
    /// The records of `names` that exist, with their fields `keys`.
    fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error>;
    /// Saves every record of `records` in one request.
    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error>;
    /// Deletes every record of `names`; one already gone counts as deleted.
    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error>;
    /// Whether a field may hold a file, as a large detail or a preview needs.
    fn takes_assets(&self) -> bool {
        false
    }
}

/// Why a request did not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The request failed, as the text says.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

/// A record to save: its type, its name and the fields to write, keys not given keeping their values.
pub type Save = (String, String, Vec<(String, Value)>);

/// A record as an answer holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its name in the default zone.
    pub name: String,
    /// Its type.
    pub kind: String,
    /// When it was last written, in seconds since 1970, if the answer said.
    pub modified: Option<f64>,
    /// Its numbers and texts; a field whose encrypted twin holds a text is that text as a sealed [`Value::Private`].
    pub fields: Fields,
}

/// How often the bridge looks for the iPhone's commands (R131): often while the iPhone's presence record is fresh,
/// seldom otherwise, so the quota of phase 21 lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadence {
    /// The interval while the iPhone was in front lately.
    pub often: Duration,
    /// The interval otherwise.
    pub seldom: Duration,
    /// How long after the presence record's last time the iPhone counts as in front.
    pub fresh_for: Duration,
}

impl Cadence {
    /// Every 2 s while the presence record is younger than `fresh_for`, else every 60 s.
    pub fn new(fresh_for: Duration) -> Cadence {
        Cadence {
            often: Duration::from_secs(2),
            seldom: Duration::from_secs(60),
            fresh_for,
        }
    }

    /// Whether the presence record written at `seen` counts as fresh at `now`, both in milliseconds since 1970; a time
    /// ahead of `now` counts as written now.
    pub fn is_fresh(&self, seen: Option<f64>, now: f64) -> bool {
        let fresh_ms = self.fresh_for.as_secs_f64() * 1000.0;
        seen.is_some_and(|seen| (now - seen).max(0.0) < fresh_ms)
    }

    /// How long to wait before the next poll, given the presence record's time `seen` at `now`.
    pub fn next(&self, seen: Option<f64>, now: f64) -> Duration {
        if self.is_fresh(seen, now) {
            self.often
        } else {
            self.seldom
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTES_2: Duration = Duration::from_secs(120);

    #[test]
    fn a_fresh_presence_polls_every_two_seconds_and_a_stale_one_every_minute() {
        let cadence = Cadence::new(MINUTES_2);
        let now = 1_000_000_000.0;
        assert_eq!(cadence.next(Some(now - 1_000.0), now), Duration::from_secs(2));
        assert_eq!(cadence.next(Some(now - 119_999.0), now), Duration::from_secs(2));
        assert_eq!(cadence.next(Some(now - 120_000.0), now), Duration::from_secs(60));
        assert_eq!(cadence.next(None, now), Duration::from_secs(60));
    }

    #[test]
    fn a_presence_from_a_clock_ahead_counts_as_fresh() {
        let cadence = Cadence::new(MINUTES_2);
        assert!(cadence.is_fresh(Some(2_000.0), 1_000.0));
    }
}
