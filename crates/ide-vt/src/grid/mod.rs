//! The screen and its history (E4): the rows of the screen, top first, and the rows that scrolled off its top in a
//! ring buffer, the most recent last. Scrolling moves rows, never cells.

mod reflow;
pub mod resize;

use std::borrow::Cow;
use std::ops::Range;

use crate::cell::{CellFlags, Row};
use crate::history::History;
use crate::rows::Rows;
use crate::style::{StyleId, Styles};

/// How many of the newest history rows stay unpacked, as those are the ones scrolled back to most.
const OPEN_ROWS: usize = 500;

/// What tells the contents of one grid's rows apart: two rows, now or at different times, with the same version hold the
/// same cells and extras, in styles that look the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowVersion {
    /// A row of the screen, by `Rows::version`.
    Screen(u64),
    /// A row of the history, by its global line; its rows only change with `edits`.
    History { edits: u64, line: u64 },
}

/// The rows of one screen and its history.
#[derive(Debug, Clone)]
pub struct Grid {
    /// The visible rows, top first.
    rows: Rows,
    /// The rows above the screen, oldest first.
    history: History,
    /// The most rows the history keeps.
    max_history: usize,
    /// The most bytes the history takes (`History::bytes`), give or take a page.
    max_history_bytes: usize,
    columns: usize,
    /// How many rows the history dropped from its top, so that a global line number stays with its row.
    dropped: u64,
    /// How many rows the view is scrolled back into the history, never more than it holds.
    display_offset: usize,
    /// The serial the next new row gets.
    serial: u64,
    /// Counts what changed rows of the history in place or gave them other global lines.
    history_edits: u64,
    /// Rewraps with all rows unpacked at hand, as the tests compare against.
    #[cfg(test)]
    reflow_whole: bool,
}

impl Grid {
    /// An empty screen of `lines` × `columns` with room for `max_history` rows of history.
    pub fn new(lines: usize, columns: usize, max_history: usize) -> Grid {
        let mut serial = 0;
        Grid {
            rows: (0..lines)
                .map(|_| {
                    serial += 1;
                    let mut row = Row::new(columns, StyleId(0));
                    row.serial = serial;
                    row
                })
                .collect(),
            history: History::default(),
            max_history,
            max_history_bytes: usize::MAX,
            columns,
            dropped: 0,
            display_offset: 0,
            serial,
            history_edits: 0,
            #[cfg(test)]
            reflow_whole: false,
        }
    }

    /// The visible rows, top first.
    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    /// Visible row `line`, to write into.
    pub fn row_mut(&mut self, line: usize) -> &mut Row {
        &mut self.rows[line]
    }

    /// Every visible row, to change in place, in no particular order.
    pub fn rows_mut(&mut self) -> impl Iterator<Item = &mut Row> {
        self.rows.each_mut()
    }

    /// The rows above the screen, oldest first.
    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn max_history(&self) -> usize {
        self.max_history
    }

    /// How many rows the history dropped from its top: the global number of its first row.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// How many rows the view is scrolled back into the history.
    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    /// Scrolls the view `offset` rows back into the history, at most to its top.
    pub fn set_display_offset(&mut self, offset: usize) {
        self.display_offset = offset.min(self.history.len());
    }

    /// Scrolls the view so that global line `line` is at its top, or as near as the history allows.
    pub fn scroll_view_to(&mut self, line: u64) {
        let index = usize::try_from(line.saturating_sub(self.dropped)).unwrap_or(usize::MAX);
        self.display_offset = self.history.len().saturating_sub(index);
    }

    /// The row at the view's top, counted from the top of the history.
    pub fn view_top(&self) -> usize {
        self.history.len() - self.display_offset
    }

    /// Lets the history take at most `bytes` (`History::bytes`) besides at most `max_history` rows; it drops its
    /// oldest rows as it goes over.
    pub fn set_max_history_bytes(&mut self, bytes: usize) {
        self.max_history_bytes = bytes;
    }

    /// How many of the history's newest rows stay unpacked on a screen of `lines`: those in view, and at least
    /// `OPEN_ROWS`.
    pub(crate) fn open_rows(&self, lines: usize) -> usize {
        (self.display_offset + lines).max(OPEN_ROWS)
    }

    /// Packs up to `most` of the history's older rows, keeping the newest `keep` open; how many it packed. Once
    /// nothing is left to pack, the memory kept for the history's next page goes too.
    pub fn pack_history(&mut self, keep: usize, most: usize) -> usize {
        let packed = self.history.pack(keep, most);
        if packed == 0 {
            self.history.release_spare();
        }
        packed
    }

    /// Gives the history's pages tables of their own, so that the screens' table can change (`History::freeze`).
    pub(crate) fn freeze_history(&mut self, styles: &Styles) {
        self.history.freeze(styles);
    }

    /// Clears `flag` of the last cell of the history's newest row.
    pub(crate) fn clear_history_flag(&mut self, flag: CellFlags) {
        self.history_edits += 1;
        self.history.clear_last_flag(flag);
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    /// A new serial for a row written anew.
    pub fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// How many rows were written anew so far, as the serials count them.
    pub fn rows_written(&self) -> u64 {
        self.serial
    }

    pub(crate) fn set_columns(&mut self, columns: usize) {
        self.columns = columns;
    }

    /// Visible rows.
    pub fn lines(&self) -> usize {
        self.rows.len()
    }

    /// Text moves up within `region`; at the top of the screen the rows that leave go into the history, their styles
    /// looked up in `styles`, else they go; new rows at the region's bottom are blank in `blank`.
    pub fn scroll_up(&mut self, region: Range<usize>, count: usize, blank: StyleId, styles: &Styles) {
        let count = count.min(region.len());
        if count == 0 {
            return;
        }
        if region.start == 0 && self.max_history > 0 {
            // The history keeps a copy of what each row leaving the top holds; the row comes back in as a blank one.
            for line in 0..count {
                while !self.history.is_empty()
                    && (self.history.len() >= self.max_history || self.history.bytes() > self.max_history_bytes)
                {
                    self.dropped += 1;
                    self.history.drop_front();
                }
                self.history.push_back(&self.rows[line], styles);
            }
            if self.display_offset != 0 {
                self.display_offset = (self.display_offset + count).min(self.history.len());
            }
        }
        self.rows.rotate_up(region.clone(), count);
        self.reset_rows(region.end - count..region.end, blank);
    }

    /// Text moves down within `region`; new rows at the region's top are blank in `blank`.
    pub fn scroll_down(&mut self, region: Range<usize>, count: usize, blank: StyleId) {
        let count = count.min(region.len());
        self.rows.rotate_down(region.clone(), count);
        self.reset_rows(region.start..region.start + count, blank);
    }

    /// Blanks the rows of `range` in `blank`.
    pub fn reset_rows(&mut self, range: Range<usize>, blank: StyleId) {
        let end = range.end.min(self.rows.len());
        for index in range.start.min(end)..end {
            let serial = self.next_serial();
            let row = &mut self.rows[index];
            row.reset(blank);
            row.serial = serial;
        }
    }

    /// The global line number of the row with `serial`, if the grid still has it.
    pub fn find_serial(&self, serial: u64) -> Option<u64> {
        let index = self
            .history
            .serials()
            .chain(self.rows.iter().map(|row| row.serial))
            .position(|known| known == serial)?;
        Some(self.global(index))
    }

    pub fn clear_history(&mut self) {
        self.dropped += self.history.len() as u64;
        self.history.clear();
        self.display_offset = 0;
    }

    /// The global number of the row at `line` from the top of the history.
    pub fn global(&self, line: usize) -> u64 {
        self.dropped + line as u64
    }

    /// The global number of screen line `line` as the view shows it, scrolled back or not.
    pub fn global_of_view(&self, line: usize) -> u64 {
        self.dropped + (self.view_top() + line) as u64
    }

    /// The view line of global line `line`, if it shows.
    pub fn view_of_global(&self, line: u64) -> Option<usize> {
        let top = self.global_of_view(0);
        let index = usize::try_from(line.checked_sub(top)?).ok()?;
        (index < self.lines()).then_some(index)
    }

    /// The row with global number `line`, if the grid still has it.
    pub fn row_global(&self, line: u64) -> Option<Cow<'_, Row>> {
        let index = usize::try_from(line.checked_sub(self.dropped)?).ok()?;
        self.row_in_all(index)
    }

    /// The row the view shows at `line`.
    pub fn view_row(&self, line: usize) -> Option<Cow<'_, Row>> {
        self.row_in_all(self.view_top() + line)
    }

    /// Scrolls the view by `lines`, positive into the history; clamped to the history there is.
    pub fn scroll_view(&mut self, lines: isize) {
        let target = isize::try_from(self.display_offset).unwrap_or(0) + lines;
        let most = isize::try_from(self.history.len()).unwrap_or(0);
        self.display_offset = usize::try_from(target.clamp(0, most)).unwrap_or(0);
    }

    /// Scrolls the screen's first `used` rows, those down to the last one that is not empty, into the history and
    /// blanks the screen, as clearing the whole screen does on the main screen.
    pub fn clear_viewport(&mut self, used: usize, blank: StyleId, styles: &Styles) {
        let lines = self.lines();
        self.scroll_up(0..lines, used, blank, styles);
        self.reset_rows(0..lines - used, blank);
    }

    /// Row `line` counted from the top of the history, the screen's rows after it; a packed row of the history
    /// comes unpacked into a copy.
    pub fn row_in_all(&self, line: usize) -> Option<Cow<'_, Row>> {
        match line.checked_sub(self.history.len()) {
            None => self.history.get(line),
            Some(screen) => self.rows.get(screen).map(Cow::Borrowed),
        }
    }

    /// The rows from row `line` counted from the top of the history on, the screen's rows after it.
    pub fn rows_from(&self, line: usize) -> impl Iterator<Item = Cow<'_, Row>> {
        let on_screen = line.saturating_sub(self.history.len());
        let screen = self.rows.iter().skip(on_screen).map(Cow::Borrowed);
        self.history.iter_from(line).chain(screen)
    }

    /// The serial of row `line` counted from the top of the history, the screen's rows after it, without copying the
    /// row.
    pub fn serial_in_all(&self, line: usize) -> Option<u64> {
        match line.checked_sub(self.history.len()) {
            None => self.history.serial(line),
            Some(screen) => self.rows.get(screen).map(|row| row.serial),
        }
    }

    /// The version of the row with global number `line`, if the grid still has it, without copying the row.
    pub fn version_global(&self, line: u64) -> Option<RowVersion> {
        let index = usize::try_from(line.checked_sub(self.dropped)?).ok()?;
        match index.checked_sub(self.history.len()) {
            None => Some(RowVersion::History {
                edits: self.history_edits,
                line,
            }),
            Some(screen) => self.rows.version(screen).map(RowVersion::Screen),
        }
    }

    /// The extras of row `line` counted from the top of the history, the screen's rows after it, without copying the
    /// row.
    pub fn extras_in_all(&self, line: usize) -> Option<&[(u16, crate::cell::Extra)]> {
        match line.checked_sub(self.history.len()) {
            None => self.history.extras_of(line),
            Some(screen) => self.rows.get(screen).map(|row| row.extras.as_slice()),
        }
    }

    /// The serial of the row the view shows at `line`.
    pub fn view_serial(&self, line: usize) -> Option<u64> {
        self.serial_in_all(self.view_top() + line)
    }

    /// Clears the flag that row `line` wraps into the next.
    pub fn unwrap(&mut self, line: usize) {
        if let Some(row) = self.rows.get_mut(line)
            && let Some(cell) = row.cells.last_mut()
        {
            // Taking a flag away leaves only blanker cells, so the row's written extent stays right.
            cell.flags.remove(CellFlags::WRAPPED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_of(lines: &[char], history: usize) -> Grid {
        let mut grid = Grid::new(lines.len(), 2, history);
        for (line, &c) in lines.iter().enumerate() {
            let row = &mut grid.rows[line];
            row.cells[0].c = c;
            row.touch(1);
        }
        grid
    }

    fn firsts(grid: &Grid) -> String {
        grid.rows.iter().map(|row| row.cells[0].c).collect()
    }

    #[test]
    fn scrolling_up_from_the_top_keeps_history_and_rows_below_the_region() {
        let mut grid = grid_of(&['a', 'b', 'c', 'd'], 10);
        grid.scroll_up(0..3, 1, StyleId(0), &Styles::default());
        assert_eq!(firsts(&grid), "bc d");
        assert_eq!(grid.history.len(), 1);
        assert_eq!(grid.history.get(0).unwrap().cells[0].c, 'a');
    }

    #[test]
    fn scrolling_inside_a_region_keeps_no_history() {
        let mut grid = grid_of(&['a', 'b', 'c', 'd'], 10);
        grid.scroll_up(1..3, 1, StyleId(0), &Styles::default());
        assert_eq!(firsts(&grid), "ac d");
        grid.scroll_down(1..4, 2, StyleId(0));
        assert_eq!(firsts(&grid), "a  c");
        assert!(grid.history.is_empty());
    }

    /// A grid of `lines` rows and room for `most` rows of history, `history` of them filled, the view scrolled back
    /// as far as it goes.
    fn scrolled_back(lines: usize, history: usize, most: usize) -> Grid {
        let mut grid = Grid::new(lines, 1, most);
        for _ in 0..history {
            grid.scroll_up(0..lines, 1, StyleId(0), &Styles::default());
        }
        grid.set_display_offset(usize::MAX);
        grid
    }

    #[test]
    fn the_view_scrolls_back_no_further_than_the_history() {
        let mut grid = scrolled_back(3, 5, 100);
        assert_eq!(grid.display_offset(), 5);
        grid.scroll_view(10);
        assert_eq!(grid.display_offset(), 5);
        grid.scroll_view(-100);
        assert_eq!(grid.display_offset(), 0);
        grid.scroll_view_to(0);
        assert_eq!(grid.view_top(), 0);
        grid.scroll_view_to(grid.global(2));
        assert_eq!((grid.view_top(), grid.global_of_view(0)), (2, 2));
        grid.scroll_view_to(grid.global(7));
        assert_eq!(grid.display_offset(), 0, "a line on the screen shows the live screen");
    }

    #[test]
    fn the_view_stays_within_the_history_as_it_shrinks() {
        let mut grid = scrolled_back(3, 5, 100);
        let mut cursor = resize::Place {
            line: 2,
            column: 0,
            wrap_pending: false,
        };
        let mut saved = cursor;
        let styles = Styles::default();
        grid.resize(false, (6, 1), (&mut cursor, &mut saved), &|_, _| true, &styles);
        assert_eq!(grid.history().len(), 2, "three rows came back to the screen");
        assert_eq!(grid.display_offset(), 2);
        assert!(grid.view_row(0).is_some());
        grid.clear_history();
        assert_eq!((grid.display_offset(), grid.view_top()), (0, 0));
    }

    #[test]
    fn a_full_history_keeps_the_view_on_its_rows_until_they_go() {
        let mut grid = scrolled_back(2, 4, 4);
        grid.set_display_offset(2);
        let shown = grid.view_serial(0);
        grid.scroll_up(0..2, 1, StyleId(0), &Styles::default());
        assert_eq!((grid.display_offset(), grid.view_serial(0)), (3, shown));
        grid.scroll_up(0..2, 2, StyleId(0), &Styles::default());
        assert_eq!(
            grid.display_offset(),
            4,
            "at the top of the history once the rows shown went"
        );
    }

    #[test]
    fn the_history_drops_its_oldest_pages_once_it_takes_more_than_its_bytes() {
        let budget = 1 << 20;
        let mut grid = Grid::new(2, 200, 100_000);
        grid.set_max_history_bytes(budget);
        let mut most = 0;
        for n in 0..20_000 {
            let row = grid.row_mut(0);
            for (cell, c) in row.cells.iter_mut().zip(format!("{n} ").chars().cycle()) {
                cell.c = c;
            }
            row.touch_all();
            grid.scroll_up(0..2, 1, StyleId(0), &Styles::default());
            most = most.max(grid.history().bytes());
        }
        let page = (1 << 15) * std::mem::size_of::<crate::cell::Cell>() + 1024 * 64;
        assert!(most <= budget + page, "{most} bytes for a budget of {budget}");
        assert!(grid.history().len() < 10_000);
        assert_eq!(grid.dropped() + grid.history().len() as u64, 20_000);
        assert_eq!(
            grid.history()
                .get(grid.history().len() - 1)
                .unwrap()
                .text()
                .split(' ')
                .next(),
            Some("19999")
        );
    }

    #[test]
    fn the_history_drops_its_oldest_row_when_full() {
        let mut grid = grid_of(&['a', 'b'], 1);
        grid.scroll_up(0..2, 2, StyleId(0), &Styles::default());
        assert_eq!(grid.history.len(), 1);
        assert_eq!(grid.history.get(0).unwrap().cells[0].c, 'b');
    }
}
