//! What moves on a transport's streams, so that a call's deadline measures silence and not the size of an answer
//! (E469): the time a frame spends moving, in either direction, is taken off the time its calls waited.

use std::time::{Duration, Instant};

/// The slowest a frame may move for the deadlines to wait with it, in bytes per second; a peer that drips below it does
/// not hold calls.
pub(crate) const FLOOR: u32 = 1024;

/// How soon a call past its deadline is looked at again while a frame is under way.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The frame under way.
#[derive(Debug, Clone, Copy)]
struct Frame {
    began: Instant,
    last: Instant,
    bytes: usize,
}

impl Frame {
    fn worth(&self) -> Duration {
        worth(self.bytes)
    }

    /// The time it moved, up to its last bytes.
    fn moved(&self) -> Duration {
        self.last.saturating_duration_since(self.began).min(self.worth())
    }

    /// Whether it still moves at `now`, for a call that waits `timeout`.
    fn is_alive(&self, now: Instant, timeout: Duration) -> bool {
        now.saturating_duration_since(self.last) < timeout
            && now.saturating_duration_since(self.began) < timeout + self.worth()
    }
}

/// The messages that came in part, whose pieces move as one: the time between two of them counts as well.
#[derive(Debug, Clone, Copy)]
struct Unfinished {
    last: Instant,
    bytes: usize,
    /// The time from its first bytes to its last, without `aside`.
    moved: Duration,
    /// What frames of other messages moved since its last piece, which counts as theirs.
    aside: Duration,
}

impl Unfinished {
    fn moved(&self) -> Duration {
        self.moved.min(worth(self.bytes))
    }
}

/// The time `bytes` are worth at [`FLOOR`].
fn worth(bytes: usize) -> Duration {
    Duration::from_secs(u64::try_from(bytes).unwrap_or(u64::MAX)) / FLOOR
}

/// One direction of a transport.
#[derive(Debug, Default)]
pub(crate) struct Moving {
    frame: Option<Frame>,
    unfinished: Option<Unfinished>,
    /// The time the frames before this one moved.
    before: Duration,
    /// When the other side last made room for more, which a frame it takes at once does not tell.
    flowed: Option<Instant>,
}

impl Moving {
    /// A frame starts with `bytes` of it there.
    pub(crate) fn begin(&mut self, now: Instant, bytes: usize) {
        self.end();
        self.frame = Some(Frame {
            began: now,
            last: now,
            bytes,
        });
    }

    /// `bytes` more of the frame under way moved, or the first of one.
    pub(crate) fn moved(&mut self, now: Instant, bytes: usize) {
        match &mut self.frame {
            Some(frame) => {
                if frame.bytes > 0 {
                    self.flowed = Some(now);
                }
                frame.last = now;
                frame.bytes = frame.bytes.saturating_add(bytes);
            }
            None => self.begin(now, bytes),
        }
    }

    /// The next of several frames gets its turn.
    pub(crate) fn flows(&mut self, now: Instant) {
        self.flowed = Some(now);
    }

    /// Whether the other side made room for more since `since`.
    pub(crate) fn flowed_since(&self, since: Instant) -> bool {
        self.flowed.is_some_and(|flowed| flowed >= since)
    }

    /// The frame under way is whole.
    pub(crate) fn end(&mut self) {
        if let Some(frame) = self.frame.take() {
            let moved = frame.moved();
            self.before += moved;
            if let Some(unfinished) = &mut self.unfinished {
                unfinished.aside += moved;
            }
        }
    }

    /// The frame under way is whole and was a piece; `more` tells whether a message still lacks some.
    pub(crate) fn end_piece(&mut self, more: bool) {
        if let Some(frame) = self.frame.take() {
            let message = self.unfinished.get_or_insert(Unfinished {
                last: frame.began,
                bytes: 0,
                moved: Duration::ZERO,
                aside: Duration::ZERO,
            });
            let since = frame.last.saturating_duration_since(message.last);
            message.moved += since.saturating_sub(message.aside);
            (message.last, message.aside) = (frame.last, Duration::ZERO);
            message.bytes = message.bytes.saturating_add(frame.bytes);
        }
        if !more && let Some(message) = self.unfinished.take() {
            self.before += message.moved();
        }
    }

    pub(crate) fn total(&self) -> Duration {
        let unfinished = self.unfinished.map_or(Duration::ZERO, |message| message.moved());
        self.before + unfinished + self.frame.map_or(Duration::ZERO, |frame| frame.moved())
    }

    /// A wait of `timeout` that starts at `now`.
    pub(crate) fn wait(&self, now: Instant, timeout: Duration) -> Wait {
        Wait {
            since: now,
            moved: self.total(),
            timeout,
        }
    }

    /// When to look at `wait` again, or `None` once its deadline passed and nothing moves.
    pub(crate) fn left(&self, wait: &Wait, now: Instant) -> Option<Duration> {
        let moved = self.total().saturating_sub(wait.moved);
        let silent = now.saturating_duration_since(wait.since).saturating_sub(moved);
        match wait.timeout.checked_sub(silent) {
            Some(left) if !left.is_zero() => Some(left),
            _ => (self.frame)
                .is_some_and(|frame| frame.is_alive(now, wait.timeout))
                .then_some(LOOK_AGAIN),
        }
    }
}

/// A call's wait on one direction.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wait {
    since: Instant,
    /// What had moved when it began.
    moved: Duration,
    pub(crate) timeout: Duration,
}

#[cfg(test)]
mod tests;
