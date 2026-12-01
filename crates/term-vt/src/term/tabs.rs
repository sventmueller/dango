//! Tab stops: every eight columns until a program sets its own.

/// Tab stops every this many columns, until a program sets its own.
const TAB_WIDTH: usize = 8;

/// Whether each column has a tab stop.
#[derive(Debug)]
pub(super) struct TabStops(Vec<bool>);

impl TabStops {
    /// The stops every `TAB_WIDTH` columns of `columns`.
    pub(super) fn new(columns: usize) -> TabStops {
        TabStops((0..columns).map(|column| column % TAB_WIDTH == 0).collect())
    }

    /// The stops every `TAB_WIDTH` columns again.
    pub(super) fn reset(&mut self) {
        *self = TabStops::new(self.0.len());
    }

    /// For `columns` columns, those added with the stops of `new`.
    pub(super) fn resize(&mut self, columns: usize) {
        let old = self.0.len();
        self.0.resize(columns, false);
        for (column, tab) in self.0.iter_mut().enumerate().skip(old) {
            *tab = column % TAB_WIDTH == 0;
        }
    }

    pub(super) fn set(&mut self, column: usize, stop: bool) {
        self.0[column] = stop;
    }

    pub(super) fn clear_all(&mut self) {
        self.0.fill(false);
    }

    /// The column `count` stops right of `column`, or the last one.
    pub(super) fn forward(&self, mut column: usize, count: u16) -> usize {
        let columns = self.0.len();
        for _ in 0..count {
            if column == columns - 1 {
                break;
            }
            for next in column + 1..columns {
                column = next;
                if self.0[column] {
                    break;
                }
            }
        }
        column
    }

    /// The column `count` stops left of `column`, or the first one.
    pub(super) fn backward(&self, mut column: usize, count: u16) -> usize {
        for _ in 0..count {
            if column == 0 {
                break;
            }
            column = (0..column).rev().find(|&before| self.0[before]).unwrap_or(0);
        }
        column
    }
}
