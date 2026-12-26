//! A cell, eight bytes: its character, its style's number and its flags (E4). What few cells carry besides — joining
//! marks and emoji modifiers, links — lives in a table of the row.

use std::sync::Arc;

use crate::style::{Style, StyleId, Styles};

/// What a cell is besides its text and style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CellFlags(pub u16);

impl CellFlags {
    /// A double-width character, drawn across this cell and the next.
    pub const WIDE: CellFlags = CellFlags(1);
    /// The second half of a double-width character.
    pub const WIDE_SPACER: CellFlags = CellFlags(1 << 1);
    /// A blank at the end of a line, left where a double-width character did not fit.
    pub const LEADING_WIDE_SPACER: CellFlags = CellFlags(1 << 2);
    /// The line continues on the next row, wrapped after this cell.
    pub const WRAPPED: CellFlags = CellFlags(1 << 3);
    /// The cell has an entry in its row's table of extras.
    pub const EXTRA: CellFlags = CellFlags(1 << 4);
}

impl CellFlags {
    pub fn intersects(self, other: CellFlags) -> bool {
        self.0 & other.0 != 0
    }

    pub fn contains(self, other: CellFlags) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: CellFlags) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: CellFlags) {
        self.0 &= !other.0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// The character, a space where nothing was written.
    pub c: char,
    pub style: StyleId,
    /// Width and wrapping.
    pub flags: CellFlags,
}

impl Default for Cell {
    fn default() -> Cell {
        Cell {
            c: ' ',
            style: StyleId(0),
            flags: CellFlags::default(),
        }
    }
}

impl Cell {
    pub fn blank(style: StyleId) -> Cell {
        Cell {
            style,
            ..Cell::default()
        }
    }
}

/// What a few cells carry besides their character.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Extra {
    /// Characters of no width drawn over the cell's: combining marks, variation selectors, joiners.
    pub zero_width: ZeroWidth,
    /// The link the program put over the cell (OSC 8).
    pub link: Option<Arc<Link>>,
    /// The part of an image written into the cell (iTerm2 images, sixel).
    pub image: Option<ImagePart>,
}

/// Which cell of an image written into cells a cell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImagePart {
    /// The image's key in the terminal's graphics.
    pub key: u64,
    /// The cell's row within the image's cells.
    pub row: u16,
    /// The cell's column within the image's cells.
    pub column: u16,
}

/// Characters of no width over a cell, kept in place while they fit: a combining accent or a variation selector
/// takes two or three bytes, and a string on the heap for each cost the parser more than the character itself.
#[derive(Clone, PartialEq, Eq)]
pub struct ZeroWidth(Repr);

#[derive(Clone, PartialEq, Eq)]
enum Repr {
    Inline { len: u8, bytes: [u8; INLINE] },
    Heap(String),
}

/// The bytes kept in place, which makes the type as large as a `String`.
const INLINE: usize = 22;

/// The most bytes a cell keeps; no script stacks as many, and a program that prints marks forever would otherwise grow
/// one cell without end.
const MOST: usize = 256;

impl Default for ZeroWidth {
    fn default() -> ZeroWidth {
        ZeroWidth(Repr::Inline {
            len: 0,
            bytes: [0; INLINE],
        })
    }
}

impl ZeroWidth {
    /// Adds `c`, which is dropped where the cell holds as many as it may.
    pub fn push(&mut self, c: char) {
        if self.len() + c.len_utf8() > MOST {
            return;
        }
        let mut buffer = [0u8; 4];
        let encoded = c.encode_utf8(&mut buffer).as_bytes();
        match &mut self.0 {
            Repr::Inline { len, bytes } if usize::from(*len) + encoded.len() <= INLINE => {
                let at = usize::from(*len);
                bytes[at..at + encoded.len()].copy_from_slice(encoded);
                *len = u8::try_from(at + encoded.len()).unwrap_or(u8::MAX);
            }
            Repr::Inline { .. } => {
                let mut text = self.to_string();
                text.push(c);
                self.0 = Repr::Heap(text);
            }
            Repr::Heap(text) => text.push(c),
        }
    }
}

impl std::ops::Deref for ZeroWidth {
    type Target = str;

    fn deref(&self) -> &str {
        match &self.0 {
            // `push` writes whole characters only, so the check never fails.
            Repr::Inline { len, bytes } => std::str::from_utf8(&bytes[..usize::from(*len)]).unwrap_or_default(),
            Repr::Heap(text) => text,
        }
    }
}

impl std::fmt::Debug for ZeroWidth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&**self, f)
    }
}

impl From<&str> for ZeroWidth {
    fn from(text: &str) -> ZeroWidth {
        let mut zero_width = ZeroWidth::default();
        text.chars().for_each(|c| zero_width.push(c));
        zero_width
    }
}

/// A link of OSC 8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The program's id for the link, which joins cells of one link that wrapped.
    pub id: Option<String>,
    pub uri: String,
}

#[derive(Debug, Clone)]
pub struct Row {
    /// The cells, as many as the grid has columns.
    pub cells: Vec<Cell>,
    /// The extras, by column; kept short, so a search through it is cheap.
    pub extras: Vec<(u16, Extra)>,
    /// The row's number for anchors such as prompt marks: new for each line that is written anew, kept when the row
    /// scrolls or a wrapped line is rewrapped, so a mark stays with its line; 0 until the grid numbers it.
    pub serial: u64,
    /// The cells from here on are blank in `tail`, so blanking the row again in that style writes only those before
    /// (scrolling a mostly empty line in costs what it holds, not its width). Writers outside this type call `touch`.
    used: usize,
    tail: StyleId,
    /// The styles the cells are numbered in when the row came from the history, whose pages keep their own tables;
    /// none for a row of the screen, whose numbers are the terminal's. The default style is always number 0.
    palette: Option<Arc<Vec<Style>>>,
}

impl PartialEq for Row {
    fn eq(&self, other: &Row) -> bool {
        self.cells == other.cells && self.extras == other.extras && self.serial == other.serial
    }
}

impl Eq for Row {}

impl Row {
    pub fn new(columns: usize, style: StyleId) -> Row {
        Row {
            cells: vec![Cell::blank(style); columns],
            extras: Vec::new(),
            serial: 0,
            used: 0,
            tail: style,
            palette: None,
        }
    }

    pub fn from_parts(cells: Vec<Cell>, extras: Vec<(u16, Extra)>, serial: u64) -> Row {
        let used = cells.len();
        Row {
            cells,
            extras,
            serial,
            used,
            tail: StyleId(0),
            palette: None,
        }
    }

    /// A row as the history stored it: cells from `used` on blank in `tail`.
    pub(crate) fn from_stored(
        cells: Vec<Cell>,
        extras: Vec<(u16, Extra)>,
        serial: u64,
        (used, tail): (usize, StyleId),
        palette: Option<Arc<Vec<Style>>>,
    ) -> Row {
        Row {
            cells,
            extras,
            serial,
            used,
            tail,
            palette,
        }
    }

    pub(crate) fn palette_len(&self) -> Option<usize> {
        self.palette.as_ref().map(|palette| palette.len())
    }

    /// The style that number `id` of this row's cells stands for: from the row's palette if it came from the
    /// history, else from `styles`, the terminal's table.
    pub fn style(&self, id: StyleId, styles: &Styles) -> Style {
        match &self.palette {
            Some(palette) => palette.get(usize::from(id.0)).copied().unwrap_or_default(),
            None => styles.get(id),
        }
    }

    /// Whether the row's cells are numbered in a palette of its own rather than in the terminal's table.
    pub fn has_palette(&self) -> bool {
        self.palette.is_some()
    }

    /// Gives the row a palette of its own holding the styles of `styles` its cells use, numbered anew, so that it
    /// no longer depends on the terminal's table; a row that has one keeps it.
    pub(crate) fn detach(&mut self, styles: &Styles) {
        if self.palette.is_some() {
            return;
        }
        let mut palette = vec![Style::default()];
        let mut ids: std::collections::HashMap<StyleId, StyleId> = std::collections::HashMap::new();
        ids.insert(StyleId(0), StyleId(0));
        let mut local = |id: StyleId| {
            *ids.entry(id).or_insert_with(|| {
                palette.push(styles.get(id));
                StyleId(u16::try_from(palette.len() - 1).unwrap_or(0))
            })
        };
        for cell in &mut self.cells {
            cell.style = local(cell.style);
        }
        self.tail = local(self.tail);
        self.palette = Some(Arc::new(palette));
    }

    /// Numbers the row's styles in `styles` again and drops its palette, as when it comes back to the screen; a
    /// style that no longer fits a full table becomes the default.
    pub(crate) fn attach(&mut self, styles: &mut Styles) {
        let Some(palette) = self.palette.take() else { return };
        let mut ids: Vec<Option<StyleId>> = vec![None; palette.len()];
        let mut global = |id: StyleId| {
            let index = usize::from(id.0);
            let Some(slot) = ids.get_mut(index) else {
                return StyleId(0);
            };
            *slot.get_or_insert_with(|| styles.intern(palette[index]).unwrap_or_default())
        };
        for cell in &mut self.cells {
            cell.style = global(cell.style);
        }
        self.tail = global(self.tail);
    }

    /// Appends `tail`'s cells and extras, renumbering their styles into this row's palette when the two rows came
    /// from different pages of the history.
    pub(crate) fn append(&mut self, tail: &mut Row) {
        if self.cells.is_empty() && self.palette.is_none() {
            self.palette = tail.palette.clone();
        }
        let same = match (&self.palette, &tail.palette) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same && let (Some(theirs), Some(ours)) = (tail.palette.clone(), self.palette.as_mut()) {
            let ours = Arc::make_mut(ours);
            let mut known: crate::style::StyleMap<StyleId> = ours
                .iter()
                .enumerate()
                .map(|(index, style)| (*style, StyleId(u16::try_from(index).unwrap_or(0))))
                .collect();
            for cell in &mut tail.cells {
                let style = theirs.get(usize::from(cell.style.0)).copied().unwrap_or_default();
                cell.style = *known.entry(style).or_insert_with(|| {
                    ours.push(style);
                    StyleId(u16::try_from(ours.len() - 1).unwrap_or(0))
                });
            }
        }
        let offset = u16::try_from(self.cells.len()).unwrap_or(u16::MAX);
        self.cells.append(&mut tail.cells);
        self.extras
            .extend(tail.extras.drain(..).map(|(column, extra)| (column + offset, extra)));
    }

    /// A row of these cells, extras and serial in the palette of `like`, as when a row is split.
    pub(crate) fn split_from(like: &Row, cells: Vec<Cell>, extras: Vec<(u16, Extra)>, serial: u64) -> Row {
        let mut row = Row::from_parts(cells, extras, serial);
        row.palette = like.palette.clone();
        row
    }

    /// How far the row may be written, and the style the cells after that are blank in.
    pub(crate) fn stored(&self) -> (usize, StyleId) {
        (self.used, self.tail)
    }

    /// Notes that cells before `end` may have been written through `cells`.
    pub fn touch(&mut self, end: usize) {
        self.used = self.used.max(end.min(self.cells.len()));
    }

    /// Notes that any cell may have been written through `cells`.
    pub fn touch_all(&mut self) {
        self.used = self.cells.len();
    }

    /// Renumbers the cells' styles, `map` giving each old number its new one.
    pub fn renumber_styles(&mut self, map: &[StyleId]) {
        for cell in &mut self.cells {
            cell.style = map[usize::from(cell.style.0)];
        }
        self.tail = map.get(usize::from(self.tail.0)).copied().unwrap_or_default();
    }

    /// Blanks every cell in style `style`.
    pub fn reset(&mut self, style: StyleId) {
        debug_assert!(
            self.cells[self.used.min(self.cells.len())..]
                .iter()
                .all(|cell| *cell == Cell::blank(self.tail)),
            "a cell past `used` was written without `touch`"
        );
        let end = if style == self.tail {
            self.used.min(self.cells.len())
        } else {
            self.cells.len()
        };
        self.cells[..end].fill(Cell::blank(style));
        self.extras.clear();
        self.used = 0;
        self.tail = style;
    }

    pub fn blank(&mut self, range: std::ops::Range<usize>, style: StyleId) {
        let end = range.end.min(self.cells.len());
        let start = range.start.min(end);
        for cell in &mut self.cells[start..end] {
            *cell = Cell::blank(style);
        }
        self.extras
            .retain(|(column, _)| !(start..end).contains(&usize::from(*column)));
        if style != self.tail {
            self.touch(end);
        } else if end == self.cells.len() {
            self.used = self.used.min(start);
        }
    }

    pub fn extra(&self, column: usize) -> Option<&Extra> {
        self.extras
            .iter()
            .find(|(at, _)| usize::from(*at) == column)
            .map(|(_, extra)| extra)
    }

    /// The extras of cell `column`, made if it has none.
    pub fn extra_mut(&mut self, column: usize) -> &mut Extra {
        let at = u16::try_from(column).unwrap_or(u16::MAX);
        if let Some(index) = self.extras.iter().position(|(c, _)| *c == at) {
            return &mut self.extras[index].1;
        }
        if let Some(cell) = self.cells.get_mut(column) {
            cell.flags.insert(CellFlags::EXTRA);
        }
        self.touch(column + 1);
        self.extras.push((at, Extra::default()));
        let last = self.extras.len() - 1;
        &mut self.extras[last].1
    }

    pub fn clear_extra(&mut self, column: usize) {
        self.extras.retain(|(at, _)| usize::from(*at) != column);
        if let Some(cell) = self.cells.get_mut(column) {
            cell.flags.remove(CellFlags::EXTRA);
        }
        self.touch(column + 1);
    }

    /// Swaps cells `a` and `b` with their extras.
    pub fn swap(&mut self, a: usize, b: usize) {
        self.cells.swap(a, b);
        self.touch(a.max(b) + 1);
        for (column, _) in &mut self.extras {
            if usize::from(*column) == a {
                *column = u16::try_from(b).unwrap_or(u16::MAX);
            } else if usize::from(*column) == b {
                *column = u16::try_from(a).unwrap_or(u16::MAX);
            }
        }
    }

    /// Blanks in style `style` each half of a wide character at the columns `at` whose other half an edit took
    /// away, as xterm does; an edit splits one only at the edges of what it blanked or moved.
    pub fn mend_wide(&mut self, at: &[usize], style: StyleId) {
        for &column in at {
            let Some(cell) = self.cells.get(column) else { continue };
            let orphan = if cell.flags.contains(CellFlags::WIDE) {
                self.cells
                    .get(column + 1)
                    .is_none_or(|next| !next.flags.contains(CellFlags::WIDE_SPACER))
            } else {
                cell.flags.contains(CellFlags::WIDE_SPACER)
                    && (column == 0 || !self.cells[column - 1].flags.contains(CellFlags::WIDE))
            };
            if orphan {
                self.blank(column..column + 1, style);
            }
        }
    }

    pub fn wrapped(&self) -> bool {
        self.cells
            .last()
            .is_some_and(|cell| cell.flags.contains(CellFlags::WRAPPED))
    }

    /// The row's text, double-width characters once, zero-width ones after their cell's.
    pub fn text(&self) -> String {
        self.text_in(0..self.cells.len())
    }

    /// `text` of the cells at `columns` alone.
    pub(crate) fn text_in(&self, columns: std::ops::Range<usize>) -> String {
        let spacer = CellFlags(CellFlags::WIDE_SPACER.0 | CellFlags::LEADING_WIDE_SPACER.0);
        let mut text = String::with_capacity(columns.len());
        for (column, cell) in self.cells.iter().enumerate().take(columns.end).skip(columns.start) {
            if cell.flags.intersects(spacer) {
                continue;
            }
            text.push(cell.c);
            if cell.flags.contains(CellFlags::EXTRA)
                && let Some(extra) = self.extra(column)
            {
                text.push_str(&extra.zero_width);
            }
        }
        text
    }
}

/// Whether `c` takes no cell of its own but joins the one before it, as a combining mark does.
pub fn is_zero_width(c: char) -> bool {
    unicode_width::UnicodeWidthChar::width(c) == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_keeps_only_so_many_marks() {
        let marks = "\u{301}".repeat(100_000);
        let kept = ZeroWidth::from(marks.as_str());
        assert_eq!(kept.len(), MOST);
        assert!(marks.starts_with(&*kept));
    }
}
