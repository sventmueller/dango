//! The rows above the screen (E4, F8), oldest first, in pages as Ghostty keeps its scrollback: a row that leaves the
//! screen is copied to the end of the newest page, its cells up to the last one that is not blank in the row's
//! blank style, and the screen keeps its buffer for the row that comes in. A full history drops its oldest page
//! whole and keeps the memory for the next one. Each page numbers its cells' styles in a table of its own, as
//! Ghostty's pages do, so the terminal's table holds only the screen's styles and a history of many colours never
//! fills it; a page holds at most `PAGE_CELLS` cells, so its numbers fit. While the session is idle, and during output
//! that does not pause once open pages pile up, older pages are packed: their cells become runs of one style and flags
//! with the characters as UTF-8. Reading a row builds a copy that carries its page's table.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

use crate::cell::{Cell, CellFlags, Extra, Row};
use crate::style::{Style, StyleId, Styles};

/// The most cells a page holds before the next one starts.
const PAGE_CELLS: usize = 1 << 15;

/// The most rows a page holds before the next one starts.
const PAGE_ROWS: usize = 1 << 10;

/// The rows above the screen.
#[derive(Debug, Clone, Default)]
pub struct History {
    pages: VecDeque<Page>,
    len: usize,
    /// The cell memory of the page dropped last, for the next page.
    spare: Vec<Cell>,
    /// Scratch for renumbering a page: its number for each number the cells carry, plus one, 0 where not known yet.
    known: Vec<u16>,
    /// The sum of the pages' `Page::bytes`.
    bytes: usize,
}

#[derive(Debug, Clone)]
struct Page {
    /// The number of the page's first row, counted up from page to page without gaps, so that a row's page is found by
    /// bisection.
    first: usize,
    /// The open rows' cells one after the other; empty once packed.
    cells: Vec<Cell>,
    /// The packed rows' runs one after the other.
    runs: Vec<u8>,
    lines: VecDeque<Line>,
    /// What the lines' extras take, roughly.
    extra_bytes: usize,
    packed: bool,
    /// The styles the page's cells are numbered in once `table` is none, the default first. Each number the cells
    /// carried adds its style once, without hashing: the terminal's table already holds each style once.
    styles: Arc<Vec<Style>>,
    /// The serial of the terminal's table whose numbers the cells still carry, as rows of the screen arrive with
    /// them; the terminal has the page numbered in `styles` (`History::freeze`) before that table changes. Copying
    /// a row costs no more than its cells this way, and output of few colours never fills the table.
    table: Option<u32>,
}

impl Default for Page {
    fn default() -> Page {
        Page {
            first: 0,
            cells: Vec::new(),
            runs: Vec::new(),
            lines: VecDeque::new(),
            extra_bytes: 0,
            packed: false,
            styles: Arc::new(vec![Style::default()]),
            table: None,
        }
    }
}

/// A row of a page: where its cells or runs are, and what fills it up to its width.
#[derive(Debug, Clone)]
struct Line {
    start: usize,
    end: usize,
    columns: u16,
    tail: StyleId,
    serial: u64,
    extras: Box<[(u16, Extra)]>,
}

impl History {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.len = 0;
        self.bytes = 0;
    }

    /// Adds a copy of `row` as the newest: a row of the screen with the numbers of `styles`, the terminal's table, a
    /// row with a palette of its own numbered in its page's table.
    pub fn push_back(&mut self, row: &Row, styles: &Styles) {
        let (used, tail) = row.stored();
        let blank = Cell::blank(tail);
        let kept = row.cells[..used.min(row.cells.len())]
            .iter()
            .rposition(|cell| *cell != blank)
            .map_or(0, |last| last + 1);
        let table = (!row.has_palette()).then(|| styles.serial());
        let fits = self.pages.back().is_some_and(|page| {
            !page.packed
                && page.table == table
                && page.lines.len() < PAGE_ROWS
                && page.cells.len() + kept <= PAGE_CELLS.max(kept)
        });
        if !fits {
            let mut cells = std::mem::take(&mut self.spare);
            cells.clear();
            if cells.capacity() == 0 {
                cells.reserve(PAGE_CELLS.max(kept));
            }
            self.pages.push_back(Page {
                first: self.pages.back().map_or(0, |page| page.first + page.lines.len()),
                cells,
                table,
                ..Page::default()
            });
        }
        let Some(page) = self.pages.back_mut() else { return };
        let before = if fits { page.bytes() } else { 0 };
        let start = page.cells.len();
        page.cells.extend_from_slice(&row.cells[..kept]);
        let tail = if page.table.is_some() {
            tail
        } else {
            let space = row.palette_len().unwrap_or(styles.len());
            self.known.clear();
            self.known.resize(space, 0);
            let style_of = |id: StyleId| row.style(id, styles);
            let mut renumber = Renumber {
                palette: &mut page.styles,
                known: &mut self.known,
                style_of: &style_of,
            };
            renumber.cells(&mut page.cells[start..]);
            renumber.id(tail)
        };
        page.lines.push_back(Line {
            start,
            end: start + kept,
            columns: u16::try_from(row.cells.len()).unwrap_or(u16::MAX),
            tail,
            serial: row.serial,
            extras: row.extras.clone().into_boxed_slice(),
        });
        page.extra_bytes += extras_bytes(&row.extras);
        self.bytes = self.bytes - before + page.bytes();
        self.len += 1;
    }

    /// Numbers the pages that still carry the numbers of `styles`, the terminal's table, in tables of their own, as
    /// the terminal does before that table changes.
    pub fn freeze(&mut self, styles: &Styles) {
        let serial = styles.serial();
        let mut known = std::mem::take(&mut self.known);
        for page in &mut self.pages {
            let Some(table) = page.table else { continue };
            debug_assert_eq!(table, serial, "a page carries the numbers of a table that is gone");
            let before = page.bytes();
            let packed = page.packed;
            if packed {
                page.unpack();
            }
            known.clear();
            known.resize(styles.len(), 0);
            let style_of = |id: StyleId| styles.get(id);
            let mut renumber = Renumber {
                palette: &mut page.styles,
                known: &mut known,
                style_of: &style_of,
            };
            renumber.cells(&mut page.cells);
            for line in &mut page.lines {
                line.tail = renumber.id(line.tail);
            }
            page.table = None;
            if packed {
                page.pack();
            }
            self.bytes = self.bytes - before + page.bytes();
        }
        self.known = known;
    }

    /// The history of `rows`, oldest first, their styles looked up in `styles` unless a row carries its own.
    pub fn from_rows(rows: impl IntoIterator<Item = Row>, styles: &Styles) -> History {
        let mut history = History::default();
        for row in rows {
            history.push_back(&row, styles);
        }
        history
    }

    /// Forgets the oldest row; a page left empty goes, its memory kept for the next.
    pub fn drop_front(&mut self) {
        let Some(page) = self.pages.front_mut() else { return };
        let before = page.bytes();
        if let Some(line) = page.lines.pop_front() {
            page.first += 1;
            page.extra_bytes -= extras_bytes(&line.extras);
            self.len -= 1;
        }
        self.bytes = self.bytes - before + page.bytes();
        if page.lines.is_empty()
            && let Some(page) = self.pages.pop_front()
        {
            self.bytes -= page.bytes();
            self.keep_spare(page.cells);
        }
    }

    /// Keeps `cells`, a page's memory, for the next page when it holds more than the memory kept already.
    fn keep_spare(&mut self, cells: Vec<Cell>) {
        if cells.capacity() >= self.spare.capacity() {
            self.spare = cells;
        }
    }

    /// Lets go of the memory kept for the next page.
    pub fn release_spare(&mut self) {
        self.spare = Vec::new();
    }

    pub fn pop_front(&mut self) -> Option<Row> {
        let row = self.get(0)?.into_owned();
        self.drop_front();
        Some(row)
    }

    pub fn pop_back(&mut self) -> Option<Row> {
        let page = self.pages.back_mut()?;
        let before = page.bytes();
        let line = page.lines.pop_back()?;
        let row = page.row(&line);
        if page.packed {
            page.runs.truncate(line.start);
        } else {
            page.cells.truncate(line.start);
        }
        page.extra_bytes -= extras_bytes(&line.extras);
        self.bytes = self.bytes - before + page.bytes();
        if page.lines.is_empty()
            && let Some(page) = self.pages.pop_back()
        {
            self.bytes -= page.bytes();
        }
        self.len -= 1;
        Some(row)
    }

    /// Row `index` from the oldest, as a copy.
    pub fn get(&self, index: usize) -> Option<Cow<'_, Row>> {
        let (page, line) = self.line(index)?;
        Some(Cow::Owned(page.row(line)))
    }

    fn line(&self, index: usize) -> Option<(&Page, &Line)> {
        let (page, line) = self.place(index)?;
        let page = self.pages.get(page)?;
        Some((page, page.lines.get(line)?))
    }

    /// The page of row `index` from the oldest and the row's place in it.
    fn place(&self, index: usize) -> Option<(usize, usize)> {
        if index >= self.len {
            return None;
        }
        let row = self.pages.front()?.first + index;
        let after = self.pages.partition_point(|page| {
            #[cfg(test)]
            count(|work| work.looks += 1);
            page.first <= row
        });
        let page = after.checked_sub(1)?;
        Some((page, row - self.pages.get(page)?.first))
    }

    /// Clears `flag` on the newest row's last cell, as writing over the start of the screen's top row does for the
    /// spacer a wide character left there when it wrapped.
    pub fn clear_last_flag(&mut self, flag: CellFlags) {
        let Some(page) = self.pages.back_mut() else { return };
        let Some(line) = page.lines.back() else { return };
        if line.end - line.start < usize::from(line.columns) {
            return;
        }
        if page.packed {
            let before = page.bytes();
            page.unpack();
            self.bytes = self.bytes - before + page.bytes();
        }
        if let Some(line) = page.lines.back()
            && let Some(cell) = page.cells.get_mut(line.end.wrapping_sub(1))
        {
            cell.flags.remove(flag);
        }
    }

    /// The rows, oldest first, as copies.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = Cow<'_, Row>> {
        self.pages
            .iter()
            .flat_map(|page| page.lines.iter().map(|line| Cow::Owned(page.row(line))))
    }

    /// The rows from row `index` from the oldest on, as copies, their pages taken in order.
    pub fn iter_from(&self, index: usize) -> impl Iterator<Item = Cow<'_, Row>> {
        let (first, skipped) = self.place(index).unwrap_or((self.pages.len(), 0));
        self.pages.range(first..).enumerate().flat_map(move |(n, page)| {
            let skipped = if n == 0 { skipped } else { 0 };
            let lines = page.lines.iter().skip(skipped);
            lines.map(|line| Cow::Owned(page.row(line)))
        })
    }

    /// The serial of row `index` from the oldest, without copying the row.
    pub fn serial(&self, index: usize) -> Option<u64> {
        self.line(index).map(|(_, line)| line.serial)
    }

    /// The extras of row `index` from the oldest, without copying the row.
    pub fn extras_of(&self, index: usize) -> Option<&[(u16, Extra)]> {
        self.line(index).map(|(_, line)| &*line.extras)
    }

    /// The serials of the rows, oldest first.
    pub fn serials(&self) -> impl Iterator<Item = u64> + '_ {
        self.pages
            .iter()
            .flat_map(|page| page.lines.iter().map(|line| line.serial))
    }

    /// The extras of all rows, oldest first.
    pub fn extras(&self) -> impl Iterator<Item = &Extra> + '_ {
        self.pages.iter().flat_map(|page| {
            page.lines
                .iter()
                .flat_map(|line| line.extras.iter().map(|(_, extra)| extra))
        })
    }

    /// Takes all rows, oldest first.
    pub fn take_all(&mut self) -> Vec<Row> {
        let rows = self.iter().map(Cow::into_owned).collect();
        self.clear();
        rows
    }

    /// Packs the open pages whose rows are all older than the newest `keep`, oldest first, until at least `most`
    /// rows are packed; how many it packed, so that a caller can do the work in short steps and stop at 0.
    pub fn pack(&mut self, keep: usize, most: usize) -> usize {
        let end = self.len.saturating_sub(keep);
        let mut rows = 0;
        let mut packed = 0;
        let mut freed = Vec::new();
        for page in &mut self.pages {
            rows += page.lines.len();
            if rows > end || packed >= most {
                break;
            }
            if !page.packed {
                let before = page.bytes();
                let cells = page.pack();
                self.bytes = self.bytes - before + page.bytes();
                if cells.capacity() > freed.capacity() {
                    freed = cells;
                }
                packed += page.lines.len();
            }
        }
        self.keep_spare(freed);
        packed
    }

    /// How many open pages hold only rows older than the newest `keep`: what `pack` would pack.
    pub fn open_pages(&self, keep: usize) -> usize {
        let end = self.len.saturating_sub(keep);
        let mut rows = 0;
        let mut open = 0;
        for page in &self.pages {
            rows += page.lines.len();
            if rows > end {
                break;
            }
            open += usize::from(!page.packed);
        }
        open
    }

    /// The bytes the rows take, roughly: their cells and runs, the record of each row and its extras, not what the
    /// allocator adds.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Gives each row whose serial is still 0 the next of `next`, oldest first.
    pub(crate) fn number(&mut self, mut next: impl FnMut() -> u64) {
        for line in self.pages.iter_mut().flat_map(|page| page.lines.iter_mut()) {
            if line.serial == 0 {
                line.serial = next();
            }
        }
    }
}

/// What `extras` take, roughly: their records and their characters of no width.
fn extras_bytes(extras: &[(u16, Extra)]) -> usize {
    extras
        .iter()
        .map(|(_, extra)| std::mem::size_of::<(u16, Extra)>() + extra.zero_width.len())
        .sum()
}

/// Renumbers cells into a page's table: `known` holds the page's number for each number they carry, plus one, 0
/// where not known yet, and `style_of` tells the style of a number they carry.
struct Renumber<'a> {
    palette: &'a mut Arc<Vec<Style>>,
    known: &'a mut [u16],
    style_of: &'a dyn Fn(StyleId) -> Style,
}

impl Renumber<'_> {
    fn id(&mut self, theirs: StyleId) -> StyleId {
        let index = usize::from(theirs.0);
        if let Some(&number) = self.known.get(index)
            && number != 0
        {
            return StyleId(number - 1);
        }
        let ours = page_local(self.palette, (self.style_of)(theirs));
        if let Some(slot) = self.known.get_mut(index)
            && let Some(number) = ours.0.checked_add(1)
        {
            *slot = number;
        }
        ours
    }

    fn cells(&mut self, cells: &mut [Cell]) {
        let mut last: Option<(StyleId, StyleId)> = None;
        for cell in cells {
            let theirs = cell.style;
            let ours = match last {
                Some((before, ours)) if before == theirs => ours,
                _ => self.id(theirs),
            };
            last = Some((theirs, ours));
            cell.style = ours;
        }
    }
}

/// A number for `style` in a page's table: the default's, else a new entry. A page holds at most `PAGE_CELLS` cells
/// and `PAGE_ROWS` row tails, or one row of at most `u16::MAX` cells, and adds an entry for at most one each, so a
/// number always fits.
fn page_local(styles: &mut Arc<Vec<Style>>, style: Style) -> StyleId {
    if style == Style::default() {
        return StyleId(0);
    }
    let Ok(number) = u16::try_from(styles.len()) else {
        return StyleId(0);
    };
    Arc::make_mut(styles).push(style);
    StyleId(number)
}

#[cfg(test)]
thread_local! {
    pub(crate) static WORK: std::cell::Cell<Work> = const { std::cell::Cell::new(Work { copies: 0, looks: 0 }) };
}

/// What reading a history took.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Work {
    /// The rows copied out of it.
    pub(crate) copies: usize,
    /// The pages looked at to find a row's.
    pub(crate) looks: usize,
}

#[cfg(test)]
fn count(add: impl FnOnce(&mut Work)) {
    let mut work = WORK.get();
    add(&mut work);
    WORK.set(work);
}

impl Page {
    /// What the page takes, roughly: its cells and runs, the record of each row and its extras, and its styles.
    fn bytes(&self) -> usize {
        self.cells.capacity() * std::mem::size_of::<Cell>()
            + self.runs.capacity()
            + self.lines.len() * std::mem::size_of::<Line>()
            + self.extra_bytes
            + self.styles.capacity() * std::mem::size_of::<Style>()
    }

    fn row(&self, line: &Line) -> Row {
        #[cfg(test)]
        count(|work| work.copies += 1);
        let columns = usize::from(line.columns);
        let mut cells = Vec::with_capacity(columns);
        if self.packed {
            decode(&self.runs[line.start..line.end], &mut cells);
        } else {
            cells.extend_from_slice(&self.cells[line.start..line.end]);
        }
        let used = cells.len();
        cells.resize(columns, Cell::blank(line.tail));
        Row::from_stored(
            cells,
            line.extras.to_vec(),
            line.serial,
            (used, line.tail),
            self.table.is_none().then(|| Arc::clone(&self.styles)),
        )
    }

    /// Packs the cells into runs; the cells' memory, emptied, for a page to come.
    fn pack(&mut self) -> Vec<Cell> {
        let mut runs = Vec::with_capacity(self.cells.len() / 2);
        for line in &mut self.lines {
            let start = runs.len();
            encode(&self.cells[line.start..line.end], &mut runs);
            line.start = start;
            line.end = runs.len();
        }
        runs.shrink_to_fit();
        self.runs = runs;
        self.packed = true;
        let mut cells = std::mem::take(&mut self.cells);
        cells.clear();
        cells
    }

    fn unpack(&mut self) {
        let mut cells = Vec::new();
        for line in &mut self.lines {
            let start = cells.len();
            decode(&self.runs[line.start..line.end], &mut cells);
            line.start = start;
            line.end = cells.len();
        }
        self.cells = cells;
        self.runs = Vec::new();
        self.packed = false;
    }
}

/// `cells` as runs of one style and flags: count, style and flags as varints, then the characters as UTF-8.
fn encode(cells: &[Cell], out: &mut Vec<u8>) {
    let mut rest = cells;
    while let Some(first) = rest.first() {
        let len = rest
            .iter()
            .position(|next| next.style != first.style || next.flags != first.flags)
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(len);
        put(out, len as u64);
        put(out, u64::from(first.style.0));
        put(out, u64::from(first.flags.0));
        out.reserve(run.len());
        for cell in run {
            match u8::try_from(cell.c) {
                Ok(byte) if byte.is_ascii() => out.push(byte),
                _ => out.extend_from_slice(cell.c.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        rest = after;
    }
}

fn decode(runs: &[u8], cells: &mut Vec<Cell>) {
    let mut at = 0;
    while at < runs.len() {
        let count = take(runs, &mut at);
        let style = StyleId(u16::try_from(take(runs, &mut at)).unwrap_or(0));
        let flags = CellFlags(u16::try_from(take(runs, &mut at)).unwrap_or(0));
        for _ in 0..count {
            let Some(c) = character(runs, &mut at) else { break };
            cells.push(Cell { c, style, flags });
        }
    }
}

fn character(bytes: &[u8], at: &mut usize) -> Option<char> {
    let length = match *bytes.get(*at)? {
        byte @ 0..0x80 => {
            *at += 1;
            return Some(char::from(byte));
        }
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        _ => 4,
    };
    let c = std::str::from_utf8(bytes.get(*at..*at + length)?)
        .ok()?
        .chars()
        .next()?;
    *at += length;
    Some(c)
}

fn put(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value.to_le_bytes()[0] | 0x80);
        value >>= 7;
    }
    out.push(value.to_le_bytes()[0]);
}

fn take(bytes: &[u8], at: &mut usize) -> u64 {
    let mut value = 0;
    let mut shift = 0;
    while let Some(&byte) = bytes.get(*at) {
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            break;
        }
        shift += 7;
    }
    value
}

#[cfg(test)]
mod tests;
