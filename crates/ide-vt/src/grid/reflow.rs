//! The rows a resize rewraps, read and written one at a time (F36): the history's rows come out of their pages one by
//! one, each page going once read, and the rewrapped rows go into a new history that packs as it fills (F8), so a
//! long history is never all unpacked at once.

use std::collections::VecDeque;

use super::Grid;
use crate::cell::{Cell, Row};
use crate::history::History;
use crate::style::Styles;

/// How many rows the new history takes before it packs what is old enough.
const PACK_EVERY: usize = 256;

/// The rows of history and screen, top first, each with its index counted from the bottom.
pub(super) struct Source {
    history: History,
    screen: std::vec::IntoIter<Row>,
    left: usize,
}

impl Iterator for Source {
    type Item = (usize, Row);

    fn next(&mut self) -> Option<(usize, Row)> {
        let row = match self.history.pop_front() {
            Some(row) => row,
            None => self.screen.next()?,
        };
        self.left -= 1;
        Some((self.left, row))
    }
}

/// The rewrapped rows, top first: the newest stay at hand to be joined, cut or put on the screen, the older ones go
/// into the new history.
pub(super) struct Sink {
    history: History,
    tail: VecDeque<Row>,
    /// How many rows the tail holds: twice the screen, as the end cuts fewer rows than the screen has.
    hold: usize,
    /// The width a row shorter than it is filled up to, when the columns grew; rows that went count as dropped then.
    fill: Option<usize>,
    max_history: usize,
    /// How many of the history's newest rows stay unpacked.
    keep: usize,
    len: usize,
    /// Rows the history dropped from its top, as the grid counts them.
    dropped: u64,
    /// Of the rows it dropped, those that had no serial yet, as the grid would have numbered them first.
    unnumbered: usize,
}

impl Sink {
    /// The number of rows so far.
    pub(super) fn len(&self) -> usize {
        self.len
    }

    /// The newest row.
    pub(super) fn last_mut(&mut self) -> Option<&mut Row> {
        self.tail.back_mut()
    }

    /// Adds `row` as the newest.
    pub(super) fn push(&mut self, row: Row, styles: &Styles) {
        self.len += 1;
        self.tail.push_back(row);
        if self.tail.len() > self.hold
            && let Some(row) = self.tail.pop_front()
        {
            self.store(row, styles);
        }
    }

    /// Forgets the newest `count` rows.
    pub(super) fn cut(&mut self, count: usize) {
        let count = count.min(self.tail.len());
        self.tail.truncate(self.tail.len() - count);
        self.len -= count;
    }

    fn store(&mut self, mut row: Row, styles: &Styles) {
        if let Some(columns) = self.fill
            && row.cells.len() < columns
        {
            row.cells.resize(columns, Cell::default());
        }
        row.touch_all();
        self.history.push_back(&row, styles);
        if self.history.len() > self.max_history {
            if self.fill.is_some() {
                self.dropped += 1;
                self.unnumbered += usize::from(self.history.serial(0) == Some(0));
            }
            self.history.drop_front();
        }
        if self.len.is_multiple_of(PACK_EVERY) {
            self.history.pack(self.keep, usize::MAX);
        }
    }
}

impl Grid {
    /// Takes the rows of history and screen out of the grid, which holds none until `put`.
    pub(super) fn take_source(&mut self) -> Source {
        let history = std::mem::take(&mut self.history);
        let screen = self.rows.take_all();
        Source {
            left: history.len() + screen.len(),
            history,
            screen: screen.into_iter(),
        }
    }

    /// A sink for the rows of a screen of `lines`; `fill` is the new width when the columns grew.
    pub(super) fn sink(&self, lines: usize, fill: Option<usize>) -> Sink {
        #[cfg(test)]
        let whole = self.reflow_whole;
        #[cfg(not(test))]
        let whole = false;
        Sink {
            history: History::default(),
            tail: VecDeque::new(),
            hold: if whole { usize::MAX } else { 2 * lines },
            fill,
            max_history: self.max_history,
            keep: if whole { usize::MAX } else { self.open_rows(lines) },
            len: 0,
            dropped: 0,
            unnumbered: 0,
        }
    }

    /// Puts the rows of `sink` back: the newest `lines` as the screen, the rest as the history, rows without a serial
    /// numbered top first.
    pub(super) fn put(&mut self, mut sink: Sink, lines: usize, styles: &Styles) {
        let into_history = sink.tail.len().saturating_sub(lines);
        let rows: Vec<Row> = sink.tail.drain(..into_history).collect();
        for row in rows {
            sink.store(row, styles);
        }
        sink.history.pack(sink.keep, usize::MAX);
        for _ in 0..sink.unnumbered {
            self.next_serial();
        }
        let serial = &mut self.serial;
        sink.history.number(|| {
            *serial += 1;
            *serial
        });
        let mut screen: Vec<Row> = sink.tail.into();
        for row in &mut screen {
            if let Some(columns) = sink.fill
                && row.cells.len() < columns
            {
                row.cells.resize(columns, Cell::default());
            }
            if row.serial == 0 {
                row.serial = self.next_serial();
            }
            row.touch_all();
        }
        self.history = sink.history;
        self.rows = screen.into();
        self.dropped += sink.dropped;
        self.display_offset = self.display_offset.min(self.history.len());
    }
}

#[cfg(test)]
#[path = "reflow_tests.rs"]
mod tests;
