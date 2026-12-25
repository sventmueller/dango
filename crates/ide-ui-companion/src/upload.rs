//! What is under way for this Mac's record in iCloud, one request at a time, and what is due after it.

use std::time::{Duration, Instant};

/// How long until a write, a removal or an opening of the link that failed is tried again.
pub(crate) const RETRY: Duration = Duration::from_secs(10);

/// Where the record's saves and its removal stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Upload {
    #[default]
    Idle,
    /// A save runs, or a removal that is no longer wanted.
    UnderWay { then: Then },
    /// The removal runs, and stays owed if it fails.
    Removing,
    /// The removal is owed and goes out from this time on.
    Owed { from: Instant },
}

/// What follows the request under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    Nothing,
    Save,
    Removal,
}

/// What a look at the record starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Nothing now.
    Waits,
    /// A save where there is something new, noted with [`Upload::saves`].
    MaySave,
    /// The removal, which counts as under way.
    Removes,
}

/// What follows a request that ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    Nothing,
    Save,
    Removal,
    /// The removal failed and goes again after its pause.
    RemovalLater,
}

impl Upload {
    /// The record is to be written or removed at `now`; under way, a write is noted for afterwards.
    pub(crate) fn turn(&mut self, now: Instant) -> Turn {
        match self {
            Upload::Idle => Turn::MaySave,
            Upload::UnderWay { then } => {
                if *then == Then::Nothing {
                    *then = Then::Save;
                }
                Turn::Waits
            }
            Upload::Owed { from } if now >= *from => {
                *self = Upload::Removing;
                Turn::Removes
            }
            Upload::Removing | Upload::Owed { .. } => Turn::Waits,
        }
    }

    /// The save that [`Turn::MaySave`] allowed goes out.
    pub(crate) fn saves(&mut self) {
        *self = Upload::UnderWay { then: Then::Nothing };
    }

    /// The record is to go, from `now` on.
    pub(crate) fn owe_removal(&mut self, now: Instant) {
        match self {
            Upload::Idle | Upload::Owed { .. } => *self = Upload::Owed { from: now },
            Upload::UnderWay { then } => *then = Then::Removal,
            Upload::Removing => {}
        }
    }

    /// This app writes the record again, so it is not to go any more.
    pub(crate) fn drop_removal(&mut self) {
        match self {
            Upload::Owed { .. } => *self = Upload::Idle,
            Upload::Removing | Upload::UnderWay { then: Then::Removal } => {
                *self = Upload::UnderWay { then: Then::Save };
            }
            Upload::Idle | Upload::UnderWay { .. } => {}
        }
    }

    /// The request under way ended at `now`, `ok` or not; a removal that failed goes again from `retry` on.
    pub(crate) fn ended(&mut self, ok: bool, now: Instant, retry: Instant) -> After {
        let (next, after) = match *self {
            Upload::UnderWay { then: Then::Nothing } => (Upload::Idle, After::Nothing),
            Upload::UnderWay { then: Then::Save } => (Upload::Idle, After::Save),
            Upload::UnderWay { then: Then::Removal } => (Upload::Owed { from: now }, After::Removal),
            Upload::Removing if ok => (Upload::Idle, After::Nothing),
            Upload::Removing => (Upload::Owed { from: retry }, After::RemovalLater),
            rests @ (Upload::Idle | Upload::Owed { .. }) => (rests, After::Nothing),
        };
        *self = next;
        after
    }

    /// Whether the record is to go, also while its removal runs.
    pub(crate) fn is_removal_wanted(&self) -> bool {
        match self {
            Upload::Removing | Upload::Owed { .. } | Upload::UnderWay { then: Then::Removal } => true,
            Upload::Idle | Upload::UnderWay { .. } => false,
        }
    }

    /// Whether an owed removal goes out at `now`.
    pub(crate) fn is_removal_due(&self, now: Instant) -> bool {
        matches!(self, Upload::Owed { from } if now >= *from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Duration = Duration::from_secs(10);

    #[test]
    fn writes_asked_for_while_one_runs_become_one_that_follows() {
        let (mut upload, now) = (Upload::default(), Instant::now());
        assert_eq!(upload.turn(now), Turn::MaySave);
        assert_eq!(upload, Upload::Idle, "nothing new was written");
        upload.saves();
        assert_eq!(upload.turn(now), Turn::Waits);
        assert_eq!(upload.turn(now), Turn::Waits);
        assert_eq!(upload.ended(true, now, now + PAUSE), After::Save);
        upload.saves();
        assert_eq!(upload.ended(false, now, now + PAUSE), After::Nothing);
        assert_eq!(upload, Upload::Idle);
    }

    #[test]
    fn a_removal_that_fails_stays_owed_and_goes_again_after_each_pause_until_it_succeeds() {
        let (mut upload, mut now) = (Upload::default(), Instant::now());
        upload.owe_removal(now);
        for _ in 0..3 {
            assert!(upload.is_removal_due(now));
            assert_eq!(upload.turn(now), Turn::Removes);
            assert_eq!(upload.turn(now), Turn::Waits, "one at a time");
            assert_eq!(upload.ended(false, now, now + PAUSE), After::RemovalLater);
            let early = now + PAUSE / 2;
            assert!(!upload.is_removal_due(early));
            assert_eq!(upload.turn(early), Turn::Waits, "a change cuts no pause short");
            now += PAUSE;
        }
        assert_eq!(upload.turn(now), Turn::Removes);
        assert_eq!(upload.ended(true, now, now + PAUSE), After::Nothing);
        assert_eq!(upload, Upload::Idle);
        assert!(!upload.is_removal_due(now + PAUSE));
    }

    #[test]
    fn a_removal_follows_the_save_under_way_whatever_else_is_asked_for() {
        let (mut upload, now) = (Upload::default(), Instant::now());
        upload.saves();
        assert_eq!(upload.turn(now), Turn::Waits);
        upload.owe_removal(now);
        assert_eq!(upload.turn(now), Turn::Waits);
        assert_eq!(upload.ended(false, now, now + PAUSE), After::Removal);
        assert_eq!(upload.turn(now), Turn::Removes, "at once, though the save failed");
    }

    #[test]
    fn a_record_written_again_is_not_removed_any_more() {
        let now = Instant::now();
        let mut paused = Upload::Owed { from: now + PAUSE };
        paused.drop_removal();
        assert_eq!(paused, Upload::Idle);
        for mut upload in [Upload::Removing, Upload::UnderWay { then: Then::Removal }] {
            upload.drop_removal();
            assert_eq!(upload.ended(false, now, now + PAUSE), After::Save, "nothing is owed");
            assert_eq!(upload.turn(now), Turn::MaySave);
        }
        let mut again = Upload::Removing;
        again.drop_removal();
        again.owe_removal(now);
        assert_eq!(again.ended(true, now, now + PAUSE), After::Removal);
    }
}
