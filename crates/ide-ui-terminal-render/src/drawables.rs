//! A surface's wait for its next drawable, without a thread that waits: the render thread asks and goes on, and draws
//! once the answer came. Taking a drawable can block for a second when the layer's are all in use, and Apple tells no
//! way to know beforehand: a presented drawable may still be on screen, and one presented while the window is covered
//! may never report back.

use std::time::{Duration, Instant};

/// How long an answer may take before it counts as lost: well over the second after which a layer gives up.
const PATIENCE: Duration = Duration::from_secs(3);

/// The most that patience grows to, as each lost answer doubles it, so a layer that never answers holds few threads.
const MOST_PATIENCE: Duration = Duration::from_mins(5);

/// How long a surface rests after its layer had no drawable; a layer that can give none says so at once each time.
const REST: Duration = Duration::from_millis(100);

/// What the surface does about its next picture.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next<D> {
    /// Draw it into this.
    Draw(D),
    /// Ask the layer for a drawable under this number, and look again after the time if no answer came.
    Ask(u64, Duration),
    /// Look again after this time, or when the answer comes.
    Wait(Duration),
}

#[derive(Debug)]
enum State<D, S> {
    Idle,
    /// Asked at `since` for a drawable of `size`.
    Asked {
        since: Instant,
        size: S,
    },
    Ready {
        drawable: D,
        size: S,
    },
    /// The layer had none of `size`.
    Refused {
        until: Instant,
        size: S,
    },
}

/// The drawable a surface asked for: at most one at a time, but for those that count as lost.
#[derive(Debug)]
pub(crate) struct Drawables<D, S> {
    state: State<D, S>,
    /// The number of the last request; an answer to an earlier one comes too late.
    asked: u64,
    patience: Duration,
}

impl<D, S> Default for Drawables<D, S> {
    fn default() -> Drawables<D, S> {
        Drawables {
            state: State::Idle,
            asked: 0,
            patience: PATIENCE,
        }
    }
}

impl<D, S: PartialEq> Drawables<D, S> {
    /// What to do for a picture of `size` that waits to be drawn at `now`.
    pub(crate) fn next(&mut self, size: S, now: Instant) -> Next<D> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Ready { drawable, size: made } if made == size => return Next::Draw(drawable),
            State::Asked { since, size: asked } => {
                let left = self.patience.saturating_sub(now.duration_since(since));
                if !left.is_zero() {
                    self.state = State::Asked { since, size: asked };
                    return Next::Wait(left);
                }
                self.patience = (self.patience * 2).min(MOST_PATIENCE);
            }
            State::Refused { until, size: refused } if refused == size && now < until => {
                self.state = State::Refused { until, size: refused };
                return Next::Wait(until.duration_since(now));
            }
            State::Idle | State::Ready { .. } | State::Refused { .. } => {}
        }
        self.asked += 1;
        self.state = State::Asked { since: now, size };
        Next::Ask(self.asked, self.patience)
    }

    /// Takes the answer to request `number`; whether it is the one waited for. A drawable that comes too late goes back
    /// to its layer.
    pub(crate) fn answer(&mut self, number: u64, drawable: Option<D>, now: Instant) -> bool {
        if number != self.asked {
            return false;
        }
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Asked { size, .. } => {
                self.patience = PATIENCE;
                self.state = match drawable {
                    Some(drawable) => State::Ready { drawable, size },
                    None => State::Refused {
                        until: now + REST,
                        size,
                    },
                };
                true
            }
            other => {
                self.state = other;
                false
            }
        }
    }

    pub(crate) fn ready(&self) -> bool {
        matches!(self.state, State::Ready { .. })
    }

    /// Whether a picture waits for an answer or for the layer to be asked again.
    pub(crate) fn waiting(&self) -> bool {
        matches!(self.state, State::Asked { .. } | State::Refused { .. })
    }

    /// Gives back a drawable not drawn into, as the surface went out of sight; an answer still out is waited for.
    pub(crate) fn let_go(&mut self) {
        if !matches!(self.state, State::Asked { .. }) {
            self.state = State::Idle;
        }
    }
}

#[cfg(test)]
mod tests;
