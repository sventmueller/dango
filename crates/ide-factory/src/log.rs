//! The order log as JSON lines (E167): one file per order in the app's data folder, appended only, each line versioned
//! and numbered. A cut last line, as a crash in the middle of a write leaves it, is dropped; reading stops at a damaged
//! line in the middle, and at a line whose number does not follow the one before, since the lines after it build on
//! what is missing. A line this build does not know, of a newer version or with an event of its own, is no damage: such
//! a log is kept whole, and its order is only shown (E519).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::event::Event;
use crate::ids::OrderId;
use crate::time::Stamp;

/// The version of the log entries this build writes. Builds up to 1.0.53 take an entry of a higher version for damage
/// and cut the log there, so it rises only for what they would misread, not for fields they pass over.
pub const LOG_VERSION: u32 = 1;

/// One line of an order's log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// The entry's version.
    pub v: u32,
    pub order: OrderId,
    /// Its place in the order's log, from zero.
    pub seq: u64,
    pub at: Stamp,
    pub event: Event,
}

impl LogEntry {
    /// The entry as one line with its line break; an entry that cannot be written as JSON cannot be logged.
    pub fn line(&self) -> serde_json::Result<String> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        Ok(line)
    }
}

/// An order's log entries from `seq` on could not be written, so none of the effects that followed them ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFailure {
    pub order: OrderId,
    /// The first entry that is not on disk.
    pub seq: u64,
}

/// What reading a log found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Read {
    /// The entries that could be read, in order.
    pub entries: Vec<LogEntry>,
    /// The last line was cut and dropped.
    pub cut: bool,
    /// Reading stopped at this line, from one, because it was damaged, from a newer version, or did not follow the
    /// entry before it.
    pub stopped_at: Option<usize>,
    /// How many bytes of the text the entries read span, up to the line break after the last one.
    pub kept: usize,
    /// The last entry read ends the text without a line break.
    pub unbroken: bool,
    /// A newer build wrote in the log, so nothing of it may be cut.
    pub newer: bool,
    /// The order of the line reading stopped at, where that names one.
    pub stopped_for: Option<OrderId>,
}

/// Lifts an entry of an older version to [`LOG_VERSION`]; there is none older yet.
fn upgrade(value: serde_json::Value, _from: u64) -> serde_json::Value {
    value
}

/// What a line holds.
enum Line {
    Entry(LogEntry),
    /// An entry only a newer build can read, of the order it names; the creation of an order is taken as far as this
    /// build knows it.
    Newer(Option<OrderId>, Option<LogEntry>),
    Damaged,
}

fn line(text: &str) -> Line {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Line::Damaged;
    };
    let Some(version) = value.get("v").and_then(serde_json::Value::as_u64) else {
        return Line::Damaged;
    };
    if version > u64::from(LOG_VERSION) {
        let order = value.get("order").and_then(|o| OrderId::deserialize(o).ok());
        let created = serde_json::from_value(value)
            .ok()
            .filter(|entry: &LogEntry| matches!(entry.event, Event::Created { .. }));
        return Line::Newer(order, created);
    }
    let value = if version < u64::from(LOG_VERSION) {
        upgrade(value, version)
    } else {
        value
    };
    if let Ok(mut entry) = LogEntry::deserialize(&value) {
        entry.v = LOG_VERSION;
        return Line::Entry(entry);
    }
    match serde_json::from_value::<Envelope>(value) {
        Ok(envelope) if envelope.event.contains_key("event") => Line::Newer(Some(envelope.order), None),
        _ => Line::Damaged,
    }
}

/// What every entry has around its event, whatever build wrote it.
#[derive(Deserialize)]
#[expect(dead_code, reason = "a line without them is no entry")]
struct Envelope {
    order: OrderId,
    seq: u64,
    at: Stamp,
    event: serde_json::Map<String, serde_json::Value>,
}

/// Reads the log's `text` as far as this build can.
pub fn read(text: &str) -> Read {
    let mut out = Read::default();
    let mut next: BTreeMap<OrderId, u64> = BTreeMap::new();
    let mut start = 0;
    let mut number = 0;
    while start < text.len() {
        number += 1;
        let (content, end, broken) = match text[start..].find('\n') {
            Some(at) => (&text[start..start + at], start + at + 1, true),
            None => (&text[start..], text.len(), false),
        };
        if !content.trim().is_empty() {
            match line(content) {
                Line::Entry(entry) if next.get(&entry.order).is_none_or(|seq| *seq == entry.seq) => {
                    next.insert(entry.order.clone(), entry.seq + 1);
                    out.entries.push(entry);
                    out.kept = end;
                    out.unbroken = !broken;
                }
                Line::Damaged if !broken => out.cut = true,
                Line::Newer(order, created) => {
                    out.newer = true;
                    out.stopped_at = Some(number);
                    out.stopped_for = order;
                    out.entries.extend(created.filter(|_| number == 1));
                    break;
                }
                Line::Entry(_) | Line::Damaged => {
                    out.stopped_at = Some(number);
                    out.newer = text[end..].lines().any(|rest| matches!(line(rest), Line::Newer(..)));
                    break;
                }
            }
        }
        start = end;
    }
    out
}

/// A log put back in shape before anything is appended to it: what to keep, and what no longer counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repair {
    /// The log as it is to be: the lines read, each ending with its line break.
    pub kept: String,
    /// What came after them: a cut line, or a damaged line and everything after it.
    pub dropped: String,
}

/// How to put a log's `text` back in shape, or `None` when it is: an append after a cut line or without a line break
/// would glue the next entry to it, and entries after a damaged line would never be read again. A log a newer build wrote
/// in is left as it is.
pub fn repair(text: &str) -> Option<Repair> {
    let read = read(text);
    if read.newer || (read.kept == text.len() && !read.unbroken) {
        return None;
    }
    let mut kept = text[..read.kept].to_string();
    if read.unbroken {
        kept.push('\n');
    }
    Some(Repair {
        kept,
        dropped: text[read.kept..].to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::{LOG_VERSION, LogEntry, read, repair};
    use crate::event::{Event, Phase};
    use crate::ids::OrderId;
    use crate::time::Stamp;

    fn line(seq: u64) -> String {
        LogEntry {
            v: LOG_VERSION,
            order: OrderId("o1".into()),
            seq,
            at: Stamp::new(seq, 1000 + seq),
            event: Event::Phase { phase: Phase::Refs },
        }
        .line()
        .unwrap()
    }

    #[test]
    fn a_cut_last_line_is_dropped() {
        let text = format!("{}{}", line(0), line(1));
        let cut = &text[..text.len() - 5];
        let got = read(cut);
        assert_eq!((got.entries.len(), got.cut, got.stopped_at), (1, true, None));
        let whole = read(&text);
        assert_eq!((whole.entries.len(), whole.cut), (2, false));
    }

    #[test]
    fn a_damaged_middle_line_stops_reading() {
        let text = format!("{}garbage\n{}", line(0), line(1));
        let got = read(&text);
        assert_eq!((got.entries.len(), got.stopped_at), (1, Some(2)));
    }

    #[test]
    fn a_newer_entry_is_not_read_and_never_cut() {
        let newer = line(1).replace("\"v\":1", "\"v\":9");
        let text = format!("{}{newer}", line(0));
        let got = read(&text);
        assert_eq!((got.entries.len(), got.stopped_at, got.newer), (1, Some(2), true));
        assert_eq!(got.stopped_for, Some(OrderId("o1".into())));
        assert_eq!(repair(&text), None);
        assert_eq!(repair(&text[..text.len() - 1]), None, "without its last line break");
    }

    #[test]
    fn an_event_this_build_does_not_know_is_a_newer_builds_not_damage() {
        let unknown = line(1).replace("\"event\":\"phase\"", "\"event\":\"teleported\"");
        let text = format!("{}{unknown}{}", line(0), line(2));
        let got = read(&text);
        assert_eq!((got.entries.len(), got.stopped_at, got.newer), (1, Some(2), true));
        assert_eq!(repair(&text), None);
    }

    #[test]
    fn a_damaged_line_before_a_newer_one_is_not_cut_either() {
        let newer = line(2).replace("\"v\":1", "\"v\":2");
        let text = format!("{}garbage\n{newer}", line(0));
        assert!(read(&text).newer);
        assert_eq!(repair(&text), None);
    }

    #[test]
    fn json_that_is_no_entry_is_damage() {
        for damaged in ["{\"v\":1}", "{\"v\":1,\"order\":\"o1\",\"seq\":1,\"at\":4}", "[]", "{}"] {
            let got = read(&format!("{}{damaged}\n{}", line(0), line(1)));
            assert_eq!((got.entries.len(), got.newer), (1, false), "{damaged}");
        }
    }

    #[test]
    fn a_gap_in_the_numbers_stops_reading() {
        let got = read(&format!("{}{}{}", line(0), line(2), line(3)));
        assert_eq!((got.entries.len(), got.stopped_at), (1, Some(2)));
        let repeated = read(&format!("{}{}", line(0), line(0)));
        assert_eq!((repeated.entries.len(), repeated.stopped_at), (1, Some(2)));
    }

    #[test]
    fn a_log_in_shape_needs_no_repair() {
        assert_eq!(repair(&format!("{}{}", line(0), line(1))), None);
        assert_eq!(repair(""), None);
    }

    #[test]
    fn a_crash_in_the_middle_of_a_line_is_cut_back_to_the_last_line_break() {
        let whole = format!("{}{}", line(0), line(1));
        let cut = &whole[..whole.len() - 7];
        let repaired = repair(cut).unwrap();
        assert_eq!(repaired.kept, line(0));
        assert_eq!(format!("{}{}", repaired.kept, repaired.dropped), cut);
        let appended = format!("{}{}", repaired.kept, line(1));
        let read = read(&appended);
        assert_eq!((read.entries.len(), read.cut, read.stopped_at), (2, false, None));
    }

    #[test]
    fn a_crash_before_the_line_break_keeps_the_entry_and_adds_the_break() {
        let whole = format!("{}{}", line(0), line(1));
        let unbroken = &whole[..whole.len() - 1];
        assert_eq!(read(unbroken).entries.len(), 2);
        let repaired = repair(unbroken).unwrap();
        assert_eq!(repaired.kept, whole);
        assert!(repaired.dropped.is_empty());
        let read = read(&format!("{}{}", repaired.kept, line(2)));
        assert_eq!((read.entries.len(), read.stopped_at), (3, None));
    }

    #[test]
    fn everything_after_a_damaged_line_is_set_aside() {
        let text = format!("{}garbage\n{}", line(0), line(1));
        let repaired = repair(&text).unwrap();
        assert_eq!(repaired.kept, line(0));
        assert_eq!(repaired.dropped, format!("garbage\n{}", line(1)));
    }
}
