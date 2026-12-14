use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;

#[test]
fn data_several_owners_share_counts_once_and_is_measured_once() {
    let entry = Arc::new(vec![0u8; 1000]);
    let measured = Arc::new(AtomicUsize::new(0));
    let part = |entry: &Arc<Vec<u8>>| {
        let measured = Arc::clone(&measured);
        Part::of_arc(Kind::Timelines, entry, move |bytes| {
            measured.fetch_add(1, Ordering::Relaxed);
            bytes.len() as u64
        })
    };
    let reading = Reading::of([
        part(&entry),
        part(&entry),
        Part::own(Kind::Timelines, 10),
        Part::shared(Kind::Images, 1, 500),
        Part::shared(Kind::Images, 1, 500),
        Part::shared(Kind::Images, 2, 7),
    ]);
    assert_eq!(reading.get(Kind::Timelines), 1010);
    assert_eq!(reading.get(Kind::Images), 507);
    assert_eq!(reading.total(), 1517);
    assert_eq!(
        measured.load(Ordering::Relaxed),
        1,
        "the second owner's part is not measured"
    );
}

#[test]
fn the_same_key_counts_apart_in_two_kinds() {
    let reading = Reading::of([Part::shared(Kind::Images, 9, 4), Part::shared(Kind::Transfers, 9, 6)]);
    assert_eq!((reading.get(Kind::Images), reading.get(Kind::Transfers)), (4, 6));
}

#[test]
fn the_ledger_keeps_each_kinds_peak_and_the_peak_together() {
    let mut ledger = Ledger::default();
    ledger.record(Reading::of([Part::own(Kind::Editors, 100), Part::own(Kind::Layout, 1)]));
    ledger.record(Reading::of([Part::own(Kind::Editors, 10), Part::own(Kind::Layout, 50)]));
    assert_eq!(ledger.last().total(), 60);
    assert_eq!(ledger.peaks().get(Kind::Editors), 100);
    assert_eq!(ledger.peaks().get(Kind::Layout), 50);
    assert_eq!(
        ledger.peak_total(),
        101,
        "the peaks of the kinds came at different moments"
    );
}

/// A group of editors, terminals and agent tabs, opened, used, hidden, restored and closed, beside what outlives it.
struct App {
    /// Glyphs and highlight tables, which fill up in the first rounds and then stay.
    caches: usize,
    /// What a faulty owner keeps after each round, to show the verdict catches it.
    leaked: Vec<usize>,
    leak: usize,
}

/// The group while open: its own parts and the entries its agent timeline shares with a bridge to the iPhone.
struct Group {
    editors: Vec<String>,
    history: Vec<Vec<u8>>,
    entries: Vec<Arc<Vec<u8>>>,
    bridge: Vec<Arc<Vec<u8>>>,
    /// Rebuildable layout, which a tab let go of while it was out of view.
    layout: Option<Vec<u8>>,
}

impl Group {
    fn open() -> Group {
        let entries: Vec<Arc<Vec<u8>>> = (0..20).map(|n| Arc::new(vec![0; 1000 + n])).collect();
        Group {
            editors: vec!["fn main() {}\n".repeat(200); 3],
            history: vec![vec![0; 4096]; 2],
            bridge: entries.clone(),
            entries,
            layout: Some(vec![0; 8000]),
        }
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (self.editors.iter())
            .map(|text| Part::own(Kind::Editors, text.len()))
            .chain(
                self.history
                    .iter()
                    .map(|rows| Part::own(Kind::TerminalHistory, rows.len())),
            )
            .chain(self.layout.iter().map(|layout| Part::own(Kind::Layout, layout.len())))
            .collect();
        for entry in self.entries.iter().chain(&self.bridge) {
            parts.push(Part::of_arc(Kind::Timelines, entry, |entry| entry.len() as u64));
        }
        parts
    }
}

impl App {
    fn parts(&self, group: Option<&Group>) -> Vec<Part> {
        let mut parts = vec![Part::own(Kind::Layout, self.caches)];
        parts.extend(self.leaked.iter().map(|bytes| Part::own(Kind::Waiting, *bytes)));
        parts.extend(group.map(Group::parts).unwrap_or_default());
        parts
    }

    /// One round, the hidden group relieved as under memory pressure where `relieve` says so.
    fn round(&mut self, ledger: &mut Ledger, relieve: bool) -> Round {
        let mut peak = 0;
        let mut read = |app: &App, group: Option<&Group>| {
            let reading = Reading::of(app.parts(group));
            ledger.record(reading);
            peak = peak.max(reading.total());
        };
        let mut group = Group::open();
        self.caches = (self.caches + 30_000).min(60_000);
        read(self, Some(&group));
        group.history.iter_mut().for_each(|rows| rows.extend([0; 1024]));
        read(self, Some(&group));
        if relieve {
            group.layout = None;
        }
        read(self, Some(&group));
        let usable = if group.layout.is_none() {
            group.layout = Some(vec![0; 8000]);
            Duration::from_millis(12)
        } else {
            Duration::from_millis(2)
        };
        read(self, Some(&group));
        drop(group);
        if self.leak > 0 {
            self.leaked.push(self.leak);
        }
        read(self, None);
        Round {
            held: ledger.last().total(),
            peak,
            usable,
        }
    }
}

fn rounds(leak: usize, relieve: impl Fn(usize) -> bool) -> Vec<Round> {
    let mut app = App {
        caches: 0,
        leaked: Vec::new(),
        leak,
    };
    let mut ledger = Ledger::default();
    (0..6).map(|n| app.round(&mut ledger, relieve(n))).collect()
}

#[test]
fn repeating_the_same_group_settles_what_stays_held_after_warm_up() {
    let rounds = rounds(0, |n| n % 2 == 1);
    assert!(rounds[1].held > rounds[0].held, "the caches still fill during warm-up");
    let verdict = verdict(&rounds, 2, 0).unwrap();
    assert!(verdict.settled, "{verdict:?}");
    assert_eq!(verdict.growth, 0);
    let relieved = rounds[3];
    let kept = rounds[2];
    assert!(relieved.peak <= kept.peak, "relief does not raise the peak");
    assert!(
        relieved.usable >= kept.usable,
        "and costs the rebuild, which the verdict reports beside it"
    );
    assert_eq!(verdict.usable, relieved.usable);
    assert_eq!(verdict.peak, kept.peak);
}

#[test]
fn a_leak_per_round_does_not_settle() {
    let rounds = rounds(4096, |_| false);
    let verdict = verdict(&rounds, 2, 1024).unwrap();
    assert!(!verdict.settled, "{verdict:?}");
    assert_eq!(verdict.growth, 3 * 4096);
}

#[test]
fn small_growth_that_keeps_climbing_does_not_settle_either() {
    let round = |held| Round {
        held,
        peak: held,
        usable: Duration::ZERO,
    };
    let climbing = [round(100), round(101), round(102), round(103)];
    assert!(!verdict(&climbing, 0, 10).unwrap().settled);
    let wobbling = [round(100), round(103), round(101), round(103)];
    assert!(verdict(&wobbling, 0, 10).unwrap().settled);
    assert_eq!(
        verdict(&wobbling[..2], 1, 10),
        None,
        "one round after warm-up compares nothing"
    );
}

#[test]
fn json_bytes_count_the_text_a_value_holds() {
    assert_eq!(json_bytes("abc"), 5);
    assert_eq!(json_bytes(&vec!["x".repeat(1000)]), 1004);
    let later = Reading::of([Part::later(Kind::Waiting, || 42)]);
    assert_eq!(later.get(Kind::Waiting), 42);
}
