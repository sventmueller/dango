//! How a save ended, as the code that started it decides on it, and how long a write the lane refused is asked again.

use std::io;
use std::time::{Duration, Instant};

use ide_core::lane::Refused;
use ide_document::{ReadOnly, SaveError};
use splat_i18n::t;

/// How a save ended for the code that asked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The file holds the text, or nothing was left to write.
    Written,
    /// The user picked no file or declined to overwrite a change made outside.
    Cancelled,
    /// The file was not written; the text stays unsaved in the editor.
    Failed(Failure),
}

impl Outcome {
    /// Whether the file holds the text the save was for.
    pub(crate) fn written(self) -> bool {
        self == Outcome::Written
    }
}

/// Why a save did not write its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The document has no file to write.
    Missing,
    /// The lane had no thread for the write for too long, or the server could not be reached.
    Unavailable,
    /// The text cannot be written back as the file was, such as binary data or an unknown encoding.
    Damaged,
    /// The lane stayed full for too long.
    Overloaded,
    /// The write panicked, or the editor closed before it was over.
    Aborted,
    /// The file changed outside since the document last looked.
    Stale,
    /// The volume, the server or the file's protection refused the write.
    Refused,
}

impl Failure {
    /// The failure behind `error`.
    pub(crate) fn of(error: &SaveError) -> Failure {
        match error {
            SaveError::NoPath => Failure::Missing,
            SaveError::ReadOnly(ReadOnly::Binary | ReadOnly::Undecodable) => Failure::Damaged,
            SaveError::ReadOnly(ReadOnly::Copy) => Failure::Unavailable,
            SaveError::ReadOnly(_) => Failure::Refused,
            SaveError::ChangedOnDisk => Failure::Stale,
            SaveError::Unmappable(_) => Failure::Damaged,
            SaveError::Io(error) => match error.kind() {
                io::ErrorKind::Interrupted
                | io::ErrorKind::NotConnected
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::TimedOut => Failure::Unavailable,
                _ => Failure::Refused,
            },
        }
    }

    /// Whether every other save meanwhile would meet it too: a lane or a server out of reach.
    pub(crate) fn is_shared(self) -> bool {
        matches!(self, Failure::Overloaded | Failure::Unavailable)
    }

    /// What the user reads about a write the lane refused until the save gave up.
    pub(crate) fn refusal_text(self) -> &'static str {
        match self {
            Failure::Overloaded => {
                t("Zu viele Dateizugriffe warten gerade. Deine Änderungen sind nicht gesichert und bleiben im Editor.")
            }
            _ => {
                t("Gerade ist kein Dateizugriff möglich. Deine Änderungen sind nicht gesichert und bleiben im Editor.")
            }
        }
    }
}

/// How long a write the lane keeps refusing is asked again before the save fails.
pub(crate) const PATIENCE: Duration = Duration::from_secs(15);
/// The wait before the first renewed request; it doubles with every refusal up to `LONGEST_WAIT`.
pub(crate) const FIRST_WAIT: Duration = Duration::from_millis(50);
pub(crate) const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The refusals of one write by its lane so far, with the reason of the latest.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Refusals {
    pub(crate) since: Instant,
    pub(crate) count: u32,
    pub(crate) latest: Refused,
}

impl Refusals {
    /// The lane refused the write for the first time at `now`, for `why`.
    pub(crate) fn first(now: Instant, why: Refused) -> Refusals {
        Refusals {
            since: now,
            count: 1,
            latest: why,
        }
    }

    /// The lane refused the write again, for `why`.
    pub(crate) fn again(self, why: Refused) -> Refusals {
        Refusals {
            count: self.count.saturating_add(1),
            latest: why,
            ..self
        }
    }

    /// How long to wait at `now` before asking the lane again; past the patience, why the save fails.
    pub(crate) fn next(&self, now: Instant) -> Result<Duration, Failure> {
        let waited = now.saturating_duration_since(self.since);
        if waited >= PATIENCE {
            return Err(match self.latest {
                Refused::Full => Failure::Overloaded,
                Refused::Stopped => Failure::Unavailable,
            });
        }
        let doubled = FIRST_WAIT.saturating_mul(1 << self.count.saturating_sub(1).min(16));
        Ok(doubled.min(LONGEST_WAIT).min(PATIENCE - waited))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lane that stays full or stopped is asked again ever less often, and the save fails once the patience is
    /// spent, for the reason of the latest refusal (E310).
    #[test]
    fn a_refused_write_is_asked_again_for_a_bounded_time() {
        let start = Instant::now();
        let mut refusals = Refusals::first(start, Refused::Full);
        let mut now = start;
        let mut waits = Vec::new();
        loop {
            match refusals.next(now) {
                Ok(wait) => {
                    assert!(wait > Duration::ZERO && wait <= LONGEST_WAIT);
                    waits.push(wait);
                    now += wait;
                    refusals = refusals.again(Refused::Full);
                }
                Err(failure) => {
                    assert_eq!(failure, Failure::Overloaded);
                    break;
                }
            }
        }
        assert_eq!(
            now.duration_since(start),
            PATIENCE,
            "it gives up right when the patience is spent"
        );
        assert_eq!(&waits[..3], &[FIRST_WAIT, FIRST_WAIT * 2, FIRST_WAIT * 4]);
        assert!(waits.len() < 40, "{} requests", waits.len());
        let stopped = Refusals::first(start, Refused::Full).again(Refused::Stopped);
        assert_eq!(stopped.next(start + PATIENCE), Err(Failure::Unavailable));
        let full = Refusals::first(start, Refused::Stopped).again(Refused::Full);
        assert_eq!(full.next(start + PATIENCE), Err(Failure::Overloaded));
    }

    /// Each reason a save fails for reaches the code that decides on it apart from the others.
    #[test]
    fn save_errors_keep_their_kind() {
        let io = |kind| SaveError::Io(io::Error::from(kind));
        let cases = [
            (SaveError::NoPath, Failure::Missing),
            (SaveError::ReadOnly(ReadOnly::Binary), Failure::Damaged),
            (SaveError::ReadOnly(ReadOnly::Protected), Failure::Refused),
            (SaveError::ReadOnly(ReadOnly::Copy), Failure::Unavailable),
            (SaveError::ChangedOnDisk, Failure::Stale),
            (SaveError::Io(ide_document::store::refused()), Failure::Unavailable),
            (io(io::ErrorKind::NotConnected), Failure::Unavailable),
            (io(io::ErrorKind::PermissionDenied), Failure::Refused),
        ];
        for (error, failure) in cases {
            assert_eq!(Failure::of(&error), failure, "{error}");
        }
        assert!(!Outcome::Failed(Failure::Aborted).written());
        assert!(!Outcome::Cancelled.written());
        assert!(Outcome::Written.written());
    }
}
