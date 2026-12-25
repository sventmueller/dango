//! What there is to colour, and in which order: what is visible in the document touched last, then the rest of a
//! document nobody has typed in for a moment.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_document::{Change, Revision, Text};
use ide_extension_wire::{Edit, Failure};

use super::{Documents, Grammar, Listener, wire};
use crate::error::Error;

/// How long a document rests after an edit before what is not visible is coloured.
const QUIET: Duration = Duration::from_millis(250);

/// The bytes coloured at once, well below the most spans there may be.
pub(super) const PIECE: usize = 128 * 1024;

/// So many edits, or bytes in them, and the whole text is sent instead.
const EDITS: usize = 500;
const EDITED: usize = 256 * 1024;

/// How often in a row the service may not know the document before it waits for the next edit.
const TRIES: u32 = 2;

/// After so many failures in a row a document stays without colours.
const GIVES_UP: u32 = 3;

#[derive(Default)]
pub(super) struct Queue {
    pub(super) documents: Documents,
    closed: Vec<Job>,
    next: u64,
    /// The service is left alone until then.
    pub(super) rests_until: Option<Instant>,
    pub(super) over: bool,
}

/// The state of the service's copy of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sent {
    pub(super) run: u64,
    pub(super) revision: u64,
}

pub(super) struct Document {
    pub(super) grammar: Arc<Grammar>,
    pub(super) text: Text,
    pub(super) revision: u64,
    pub(super) visible: Range<usize>,
    pub(super) heard: Listener,
    sent: Option<Sent>,
    /// The edits since the service's copy, or since the job under way began; none if the whole text has to be sent.
    edits: Option<Vec<Edit>>,
    touched: Option<Instant>,
    /// What of this revision has its colours beside what follows `rest`: a range that was visible.
    seen: Option<Range<usize>>,
    /// Up to where the rest is coloured.
    rest: usize,
    /// Nothing is tried before the next edit.
    pub(super) failed: bool,
    /// Jobs that failed in a row.
    failures: u32,
}

pub(super) enum Job {
    Close { document: u64, grammar: u64, last: bool },
    Colour(Work),
}

/// A range to colour, with all it takes to do that without the queue.
pub(super) struct Work {
    pub(super) document: u64,
    pub(super) grammar: Arc<Grammar>,
    pub(super) text: Text,
    pub(super) revision: u64,
    pub(super) sent: Option<Sent>,
    pub(super) edits: Vec<Edit>,
    pub(super) range: Range<usize>,
}

impl Queue {
    pub(super) fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(super) fn open(&mut self, document: Document) -> u64 {
        let number = self.number();
        self.documents.insert(number, document);
        number
    }

    pub(super) fn close(&mut self, document: u64) {
        if let Some(gone) = self.documents.remove(&document) {
            let grammar = gone.grammar.number;
            let last = !self.documents.values().any(|other| other.grammar.number == grammar);
            self.closed.push(Job::Close {
                document,
                grammar,
                last,
            });
        }
    }

    /// The next job, or until when there is none; without a time only a change brings one.
    pub(super) fn next(&mut self, now: Instant) -> Result<Job, Option<Instant>> {
        if let Some(job) = self.closed.pop() {
            return Ok(job);
        }
        if let Some(until) = self.rests_until {
            if until > now {
                return Err(Some(until));
            }
            self.rests_until = None;
        }
        let waiting = self.documents.iter_mut().filter(|(_, document)| !document.failed);
        let mut later = None;
        let mut best: Option<(bool, Option<Instant>, u64, Range<usize>)> = None;
        for (number, document) in waiting {
            let (is_visible, range) = match (document.unseen(), document.uncoloured()) {
                (Some(range), _) => (true, range),
                (None, Some(range)) => {
                    let quiet = document
                        .touched
                        .map(|touched| touched + QUIET)
                        .filter(|until| *until > now);
                    if let Some(until) = quiet {
                        later = Some(later.map_or(until, |other: Instant| other.min(until)));
                        continue;
                    }
                    (false, range)
                }
                (None, None) => continue,
            };
            let rank = (is_visible, document.touched);
            if best
                .as_ref()
                .is_none_or(|(visible, touched, ..)| rank > (*visible, *touched))
            {
                best = Some((is_visible, document.touched, *number, range));
            }
        }
        let (_, _, number, range) = best.ok_or(later)?;
        let document = self.documents.get_mut(&number).ok_or(None)?;
        Ok(Job::Colour(document.work(number, range)))
    }
}

impl Document {
    pub(super) fn new(
        grammar: Arc<Grammar>,
        text: Text,
        revision: Revision,
        visible: Range<usize>,
        heard: Listener,
    ) -> Document {
        Document {
            grammar,
            text,
            revision: revision.get(),
            visible,
            heard,
            sent: None,
            edits: None,
            touched: None,
            seen: None,
            rest: 0,
            failed: false,
            failures: 0,
        }
    }

    pub(super) fn edited(&mut self, change: &Change, text: &Text) {
        let is_known = self.edits.is_some();
        self.text = text.clone();
        self.revision = change.revision.get();
        self.touched = Some(Instant::now());
        (self.seen, self.rest) = (None, 0);
        self.failed = self.failures >= GIVES_UP;
        let mut edits = self.edits.take().unwrap_or_default();
        if is_known {
            edits.push(wire(change));
            let bytes: usize = edits.iter().map(|edit| edit.text.len()).sum();
            self.edits = (edits.len() <= EDITS && bytes <= EDITED).then_some(edits);
        }
    }

    /// The job for `range`; the edits it carries are no longer the document's.
    fn work(&mut self, number: u64, range: Range<usize>) -> Work {
        let edits = self.edits.replace(Vec::new());
        Work {
            document: number,
            grammar: self.grammar.clone(),
            text: self.text.clone(),
            revision: self.revision,
            sent: self.sent.filter(|_| edits.is_some()),
            edits: edits.unwrap_or_default(),
            range,
        }
    }

    /// The visible bytes, if their colours are missing.
    fn unseen(&self) -> Option<Range<usize>> {
        let length = self.text.rope().len_bytes();
        let start = floor(&self.text, self.visible.start.min(length));
        let end = floor(&self.text, self.visible.end.min(length).min(start + PIECE));
        let known = |seen: &Range<usize>| seen.start <= start && end <= seen.end;
        let is_known = end <= self.rest || self.seen.as_ref().is_some_and(known);
        (start < end && !is_known).then_some(start..end)
    }

    /// The next bytes nobody has looked at yet.
    fn uncoloured(&self) -> Option<Range<usize>> {
        let length = self.text.rope().len_bytes();
        let end = floor(&self.text, (self.rest + PIECE).min(length));
        (self.rest < end).then_some(self.rest..end)
    }

    /// The colours of `range` are there.
    pub(super) fn coloured(&mut self, range: &Range<usize>) {
        if range.start <= self.rest {
            self.rest = self.rest.max(range.end);
        } else {
            self.seen = Some(range.clone());
        }
        if let Some(seen) = &self.seen
            && seen.start <= self.rest
        {
            self.rest = self.rest.max(seen.end);
        }
    }

    /// Notes that a job failed with `error`, which is the service's own or the document's; whether to try again without
    /// waiting for an edit.
    pub(super) fn fails(&mut self, error: &Error, is_service: bool) -> bool {
        (self.sent, self.edits) = (None, None);
        if is_service {
            return true;
        }
        self.failures += 1;
        let passing = matches!(error, Error::Extension(Failure::Unknown) | Error::Stopped);
        passing && self.failures < TRIES
    }

    /// The service has the text of `sent`.
    pub(super) fn succeeds(&mut self, sent: Option<Sent>) {
        self.sent = sent;
        self.failures = 0;
    }
}

/// The last start of a character up to `byte`.
fn floor(text: &Text, byte: usize) -> usize {
    let rope = text.rope();
    let byte = byte.min(rope.len_bytes());
    rope.char_to_byte(rope.byte_to_char(byte))
}

pub(super) fn is_boundary(text: &Text, byte: usize) -> bool {
    byte <= text.rope().len_bytes() && floor(text, byte) == byte
}

#[cfg(test)]
mod tests;
