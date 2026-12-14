//! What the app's open objects hold, by kind, and the most each kind held (E315): the owners hand in their parts, data
//! that several of them share by one key counts once, and a reading after each round of opening and closing the same
//! work tells whether the bytes held for good stop growing.

use std::collections::HashSet;
use std::time::Duration;

/// What a part of the held memory is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The rows of terminal histories.
    TerminalHistory,
    /// The pixels of images that are shown or kept to be shown.
    Images,
    /// The bytes of images and attachments still arriving or waiting for their decode.
    Transfers,
    /// The entries of agent timelines.
    Timelines,
    /// The text of editors, in their documents and text systems.
    Editors,
    /// Layout kept to draw again without measuring again: heights, fragments, runs.
    Layout,
    /// Payloads that wait for their turn: queued prompts, records due for upload.
    Waiting,
}

impl Kind {
    /// Every kind, in the order a reading lists them.
    pub const ALL: [Kind; 7] = [
        Kind::TerminalHistory,
        Kind::Images,
        Kind::Transfers,
        Kind::Timelines,
        Kind::Editors,
        Kind::Layout,
        Kind::Waiting,
    ];

    /// A short name for logs and the self-test.
    pub fn name(self) -> &'static str {
        match self {
            Kind::TerminalHistory => "terminal history",
            Kind::Images => "images",
            Kind::Transfers => "transfers",
            Kind::Timelines => "timelines",
            Kind::Editors => "editors",
            Kind::Layout => "layout",
            Kind::Waiting => "waiting",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// How large a part is: known at once, or measured where the reading is taken, which may be off the main thread.
enum Size {
    Known(u64),
    /// Found where the reading is taken.
    Measure(Box<dyn FnOnce() -> u64 + Send>),
}

/// One owner's share of the held memory.
pub struct Part {
    kind: Kind,
    /// The identity of data several owners share, such as the address of an `Arc`'s allocation; none for its own.
    shared: Option<usize>,
    size: Size,
}

impl Part {
    /// `bytes` the owner alone holds.
    pub fn own(kind: Kind, bytes: usize) -> Part {
        Part {
            kind,
            shared: None,
            size: Size::Known(bytes as u64),
        }
    }

    /// `bytes` of data that others may hold too, told apart by `key`.
    pub fn shared(kind: Kind, key: usize, bytes: usize) -> Part {
        Part {
            kind,
            shared: Some(key),
            size: Size::Known(bytes as u64),
        }
    }

    /// Data shared by `key` whose size `measure` finds, called only for the first part with that key.
    pub fn measured(kind: Kind, key: usize, measure: impl FnOnce() -> u64 + Send + 'static) -> Part {
        Part {
            kind,
            shared: Some(key),
            size: Size::Measure(Box::new(measure)),
        }
    }

    /// Data the owner alone holds whose size `measure` finds.
    pub fn later(kind: Kind, measure: impl FnOnce() -> u64 + Send + 'static) -> Part {
        Part {
            kind,
            shared: None,
            size: Size::Measure(Box::new(measure)),
        }
    }

    /// The part of an `Arc` whose size `measure` finds, counted once however many owners hand it in.
    pub fn of_arc<T: Send + Sync + 'static>(
        kind: Kind,
        data: &std::sync::Arc<T>,
        measure: impl FnOnce(&T) -> u64 + Send + 'static,
    ) -> Part {
        let data = std::sync::Arc::clone(data);
        Part::measured(kind, std::sync::Arc::as_ptr(&data).addr(), move || measure(&data))
    }
}

/// About the bytes `value` holds: the length of its JSON, which counts its text and leaves out the allocator's share.
pub fn json_bytes<T: serde::Serialize + ?Sized>(value: &T) -> u64 {
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len() as u64;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    match serde_json::to_writer(&mut count, value) {
        Ok(()) => count.0,
        Err(_) => 0,
    }
}

/// The bytes held of each kind at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reading {
    bytes: [u64; Kind::ALL.len()],
}

impl Reading {
    /// Sums `parts`, each shared key once.
    pub fn of(parts: impl IntoIterator<Item = Part>) -> Reading {
        let mut seen = HashSet::new();
        let mut reading = Reading::default();
        for part in parts {
            if part.shared.is_some_and(|key| !seen.insert((part.kind, key))) {
                continue;
            }
            let bytes = match part.size {
                Size::Known(bytes) => bytes,
                Size::Measure(measure) => measure(),
            };
            reading.bytes[part.kind.index()] += bytes;
        }
        reading
    }

    /// The bytes of `kind`.
    pub fn get(&self, kind: Kind) -> u64 {
        self.bytes[kind.index()]
    }

    /// The bytes of every kind together.
    pub fn total(&self) -> u64 {
        self.bytes.iter().sum()
    }

    /// The larger of each kind's bytes in `self` and `other`.
    fn max(self, other: Reading) -> Reading {
        let mut most = self;
        for (mine, theirs) in most.bytes.iter_mut().zip(other.bytes) {
            *mine = (*mine).max(theirs);
        }
        most
    }
}

impl std::fmt::Display for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
        write!(f, "{:.1} MiB", mib(self.total()))?;
        for kind in Kind::ALL {
            write!(f, ", {} {:.1}", kind.name(), mib(self.get(kind)))?;
        }
        Ok(())
    }
}

/// The readings taken so far: the last, each kind's peak and the peak of all kinds together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ledger {
    last: Reading,
    peaks: Reading,
    peak_total: u64,
}

impl Ledger {
    /// Notes `reading` as the latest.
    pub fn record(&mut self, reading: Reading) {
        self.last = reading;
        self.peaks = self.peaks.max(reading);
        self.peak_total = self.peak_total.max(reading.total());
    }

    /// The latest reading.
    pub fn last(&self) -> Reading {
        self.last
    }

    /// The most each kind held in any reading, which need not have been at the same moment.
    pub fn peaks(&self) -> Reading {
        self.peaks
    }

    /// The most all kinds held together in one reading.
    pub fn peak_total(&self) -> u64 {
        self.peak_total
    }
}

/// One round of opening, using, hiding, restoring and closing the same work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round {
    /// What stayed held once the round's work closed.
    pub held: u64,
    /// The most held during the round.
    pub peak: u64,
    /// How long the restored work took until it could be used again.
    pub usable: Duration,
}

/// What a series of rounds shows once the first `warm_up` of them filled the caches that stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    /// Whether what stays held after a round grew no more than the allowed slack from the first round after warm-up
    /// to the last, nor stepped up in every one of them.
    pub settled: bool,
    /// What stays held after the last round less what stayed after the first round after warm-up.
    pub growth: i64,
    /// The highest peak after warm-up.
    pub peak: u64,
    /// The longest time to usable after warm-up.
    pub usable: Duration,
}

/// Judges `rounds` after `warm_up` rounds, with `slack` bytes of growth allowed; none without two rounds to compare.
pub fn verdict(rounds: &[Round], warm_up: usize, slack: u64) -> Option<Verdict> {
    let after = rounds.get(warm_up..).filter(|after| after.len() >= 2)?;
    let (first, last) = (after.first()?, after.last()?);
    let growth = last.held.cast_signed() - first.held.cast_signed();
    let climbing = after.windows(2).all(|pair| pair[1].held > pair[0].held);
    Some(Verdict {
        settled: growth <= slack.cast_signed() && !(climbing && growth > 0 && after.len() > 2),
        growth,
        peak: after.iter().map(|round| round.peak).max().unwrap_or(0),
        usable: after.iter().map(|round| round.usable).max().unwrap_or_default(),
    })
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
