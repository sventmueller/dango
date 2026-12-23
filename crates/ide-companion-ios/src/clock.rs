//! The iPhone's clock as iCloud keeps time (E422): a command's sending time and its expiry count on the clock of the
//! Macs and servers that take it, so the iPhone adds how far its own clock lags behind theirs. The offset comes only
//! from answers of iCloud or a paired server, as the time CloudKit gives a record this iPhone just saved or the time a
//! server's status names, and is bounded (R156).

#[cfg(target_os = "ios")]
pub(crate) use live::{due, local, measured, now, offset_ms, start};

/// The largest offset taken, in milliseconds: half a command's lifetime, so a wrong measure never makes a command
/// that is still valid look expired.
pub(crate) const MOST_MS: f64 = 5.0 * 60.0 * 1000.0;
/// A measure whose save took longer than this, in milliseconds, is too vague to count.
const ROUND_TRIP_MOST_MS: f64 = 4_000.0;

/// How far iCloud's clock is ahead of this iPhone's, from a save that started at `before` and ended at `after` on this
/// iPhone's clock and that iCloud dates `server`; `None` when the save took too long to tell.
pub(crate) fn sample(before: f64, after: f64, server: f64) -> Option<f64> {
    let trip = after - before;
    if !(0.0..=ROUND_TRIP_MOST_MS).contains(&trip) || !server.is_finite() {
        return None;
    }
    Some(server - (before + after) / 2.0)
}

/// The median of `samples`, bounded to [`MOST_MS`] either way; none counts as no offset.
pub(crate) fn offset(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = match sorted.len() {
        0 => 0.0,
        n if n % 2 == 1 => sorted[n / 2],
        n => (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0,
    };
    median.clamp(-MOST_MS, MOST_MS)
}

#[cfg(target_os = "ios")]
mod live {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{offset, sample};

    /// How long a measure holds before the next one is due, in milliseconds.
    const EVERY_MS: f64 = 10.0 * 60.0 * 1000.0;
    /// How many measures the offset is the median of.
    const KEPT: usize = 5;
    const EMPTY: i64 = i64::MIN;

    static SAMPLES: [AtomicI64; KEPT] = [const { AtomicI64::new(EMPTY) }; KEPT];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    /// The offset in force, in milliseconds.
    static OFFSET: AtomicI64 = AtomicI64::new(0);
    /// When the last measure was taken, on this iPhone's clock in milliseconds.
    static MEASURED: AtomicI64 = AtomicI64::new(EMPTY);

    /// Milliseconds since 1970 on this iPhone's clock, which the simulator shares with its Mac.
    pub(crate) fn local() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    }

    /// Milliseconds since 1970 as iCloud counts them, as far as measured.
    pub(crate) fn now() -> f64 {
        local() + offset_ms()
    }

    /// The offset in force, in milliseconds.
    pub(crate) fn offset_ms() -> f64 {
        OFFSET.load(Ordering::Relaxed) as f64
    }

    /// Whether a new measure is due at this iPhone's time `now`.
    pub(crate) fn due(now: f64) -> bool {
        let last = MEASURED.load(Ordering::Relaxed);
        last == EMPTY || now - last as f64 >= EVERY_MS
    }

    /// Starts a measure; the time to hand to [`measured`] once the save ended.
    pub(crate) fn start() -> f64 {
        local()
    }

    /// Takes in a record saved between `before` and now, on this iPhone's clock, that iCloud dates `server`, all in
    /// milliseconds since 1970.
    pub(crate) fn measured(before: f64, server: f64) {
        let after = local();
        let Some(sample) = sample(before, after, server) else {
            return;
        };
        let at = NEXT.fetch_add(1, Ordering::Relaxed) % KEPT;
        SAMPLES[at].store(whole(sample), Ordering::Relaxed);
        MEASURED.store(whole(after), Ordering::Relaxed);
        let samples: Vec<f64> = (SAMPLES.iter())
            .map(|slot| slot.load(Ordering::Relaxed))
            .filter(|&slot| slot != EMPTY)
            .map(|slot| slot as f64)
            .collect();
        OFFSET.store(whole(offset(&samples)), Ordering::Relaxed);
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "milliseconds since 1970 and bounded offsets fit"
    )]
    fn whole(ms: f64) -> i64 {
        ms.round() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_tells_the_offset_from_its_middle_unless_it_took_too_long() {
        assert_eq!(sample(1_000.0, 1_200.0, 61_100.0), Some(60_000.0));
        assert_eq!(sample(1_000.0, 1_200.0, 1_100.0), Some(0.0));
        assert_eq!(sample(1_000.0, 900.0, 1_000.0), None, "a clock that ran back");
        assert_eq!(sample(0.0, ROUND_TRIP_MOST_MS + 1.0, 0.0), None);
        assert_eq!(sample(0.0, 10.0, f64::NAN), None);
    }

    #[test]
    fn the_offset_is_the_median_and_bounded() {
        assert_eq!(offset(&[]), 0.0);
        assert_eq!(offset(&[5.0, 900_000.0, 7.0]), 7.0, "one wild measure does not count");
        assert_eq!(offset(&[4.0, 8.0]), 6.0);
        assert_eq!(offset(&[3_600_000.0]), MOST_MS);
        assert_eq!(offset(&[-3_600_000.0]), -MOST_MS);
    }
}
