//! The terminal of the VT core (E4): what the parsed output does to the screen, the alternate screen, the cursor
//! and its saved copy, the scrolling region, tab stops, modes and styles; and what it reports back to the program
//! and to its owner. Its behaviour follows `alacritty_terminal`, which the reference tests hold it to (E11).

mod blocks;
mod cells;
pub mod colors;
mod glyphs;
mod images;
mod iterm;
pub(crate) mod kitty;
mod loads;
mod marks;
mod modes;
mod notify;
mod ops;
mod perform;
pub mod ratty;
mod reports;
mod sgr;
mod sixel;
pub mod status;

use std::sync::Arc;

pub use blocks::{Block, BlockState};
pub use glyphs::Glossary;
pub use images::PLACEHOLDER;
pub use marks::{Mark, MarkKind, TypedLine};
pub use modes::Modes;

use crate::cell::{Link, Row};
use crate::color::Color;
use crate::grid::Grid;
use crate::parser::Parser;
use crate::style::{Style, StyleId, Styles};

/// How many of the newest history rows stay unpacked, as those are the ones scrolled back to most.
const OPEN_ROWS: usize = 500;

/// A style table this full after compacting freed too little to compact again at once.
const STYLES_CROWDED: usize = 7 * (1 << 16) / 8;

/// The size of a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Columns.
    pub columns: usize,
    /// Screen lines.
    pub lines: usize,
}

/// A character set of the four a terminal holds (G0 to G3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Charset {
    /// ASCII as it is.
    #[default]
    Ascii,
    /// DEC's special characters and line drawing, as `ESC ( 0` selects.
    LineDrawing,
}

impl Charset {
    fn map(self, c: char) -> char {
        if self == Charset::Ascii {
            return c;
        }
        match c {
            '_' => ' ',
            '`' => '◆',
            'a' => '▒',
            'b' => '\u{2409}',
            'c' => '\u{240c}',
            'd' => '\u{240d}',
            'e' => '\u{240a}',
            'f' => '°',
            'g' => '±',
            'h' => '\u{2424}',
            'i' => '\u{240b}',
            'j' => '┘',
            'k' => '┐',
            'l' => '┌',
            'm' => '└',
            'n' => '┼',
            'o' => '⎺',
            'p' => '⎻',
            'q' => '─',
            'r' => '⎼',
            's' => '⎽',
            't' => '├',
            'u' => '┤',
            'v' => '┴',
            'w' => '┬',
            'x' => '│',
            'y' => '≤',
            'z' => '≥',
            '{' => 'π',
            '|' => '≠',
            '}' => '£',
            '~' => '·',
            _ => c,
        }
    }
}

/// Where the next character goes and how it looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    /// The line on the screen.
    pub line: usize,
    /// The column.
    pub column: usize,
    /// The style new characters get.
    pub style: Style,
    /// The link new characters get (OSC 8).
    pub link: Option<Arc<Link>>,
    /// The cursor sits past the last column; the next character wraps first.
    pub wrap_pending: bool,
    /// G0 to G3.
    pub charsets: [Charset; 4],
    /// Origin mode, as DECSC saves it with the cursor and DECRC brings it back.
    pub origin: bool,
}

impl Default for Cursor {
    fn default() -> Cursor {
        Cursor {
            line: 0,
            column: 0,
            style: Style::default(),
            link: None,
            wrap_pending: false,
            charsets: [Charset::Ascii; 4],
            origin: false,
        }
    }
}

/// What the terminal tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Bytes to write back to the program, such as answers to its questions.
    Reply(Vec<u8>),
    /// The title, or none to reset it.
    Title(Option<String>),
    /// The bell rang.
    Bell,
    /// The program put text on a clipboard (OSC 52): `c` the clipboard, `p` or `s` the selection.
    ClipboardStore(u8, String),
    /// The program asked to read a clipboard (OSC 52 with `?`); only when the owner allows it. The answer is
    /// `ESC ] 52 ; <clipboard> ; <base64> <terminator>`.
    ClipboardLoad(u8, &'static str),
    /// The program asked for the text area's size in pixels (CSI 14 t), which only the owner knows.
    TextAreaSizeRequest,
    /// The program asked for a notification (OSC 99).
    Notification(crate::scan::Notification),
    /// The program closed its notification with this identifier (OSC 99 `p=close`).
    NotificationClose(String),
    /// The program asked which of its notifications still show (OSC 99 `p=alive`); the answer carries this
    /// identifier: `ESC ] 99 ; i=<id> : p=alive ; <ids> ESC \`.
    NotificationsAlive(String),
    /// The program status records changed (OSC 7501, or a prompt that ended some); all of them, oldest first.
    ProgramStatus(Vec<status::Record>),
}

/// One terminal: parser, screens, cursor and modes.
#[derive(Debug)]
pub struct Terminal {
    parser: Parser,
    /// The screen in use.
    grid: Grid,
    /// The other screen: the alternate while the main one shows, and the other way round.
    inactive: Grid,
    cursor: Cursor,
    saved: Cursor,
    /// The other screen's cursor and saved cursor: each screen keeps its own.
    inactive_cursor: Cursor,
    inactive_saved: Cursor,
    modes: Modes,
    /// The scrolling region, top line inclusive to bottom line exclusive.
    region: std::ops::Range<usize>,
    tabs: Vec<bool>,
    active_charset: usize,
    styles: Styles,
    /// The last printed character, which REP repeats.
    preceding: Option<char>,
    title: Option<String>,
    events: Vec<Event>,
    size: Size,
    /// The kitty keyboard protocol's flags, as a stack the program pushes and pops.
    keyboard: Vec<u16>,
    /// What XTVERSION answers: the product's name and version.
    identity: String,
    /// The number of the cursor's style, while it is known; SGR and anything that swaps the cursor forget it.
    cursor_style_id: Option<StyleId>,
    /// How many rows have to be written anew before a full style table is compacted again.
    compact_after: u64,
    /// Shell integration marks, oldest first.
    marks: std::collections::VecDeque<Mark>,
    /// The number the next mark gets; it also changes when a bookmark goes.
    next_mark: u64,
    /// The working directory the shell reported last (OSC 7).
    directory: Option<Arc<crate::scan::WorkingDirectory>>,
    /// The colours the program changed.
    colors: Vec<Option<(u8, u8, u8)>>,
    /// The theme's colours, for answers.
    base_colors: Vec<(u8, u8, u8)>,
    /// The cursor's shape and blinking the program asked for (DECSCUSR); none for the user's choice.
    cursor_shape: Option<(CursorShape, bool)>,
    /// Programs may read the clipboard through OSC 52.
    clipboard_read: bool,
    /// Titles pushed with CSI 22 t, which CSI 23 t brings back.
    title_stack: Vec<Option<String>>,
    /// Notifications of OSC 99 whose chunks are still coming.
    pending: notify::Pending,
    /// The program status records of OSC 7501.
    records: status::Records,
    /// The images and their placements (E27).
    graphics: crate::graphics::Graphics,
    /// How many rows the history had dropped when placements were last checked for rows that went.
    pruned_at: u64,
    /// The global line before which no row of the screen in use carries a placement or a 3D object, so that nothing
    /// anchored has gone until the history drops past it; 0 where not known.
    anchored_from: u64,
    /// What reads files and decodes image formats for the graphics protocols; none refuses both.
    graphics_loader: GraphicsLoader,
    /// An iTerm2 file whose parts are still coming.
    iterm_parts: Option<iterm::Parts>,
    /// The glyphs registered through the Glyph Protocol.
    glossary: glyphs::Glossary,
    /// The number the last registered glyph got.
    glyph_serial: u64,
    /// About the bytes the glossary's glyphs take.
    glyph_bytes: usize,
    /// The models, placements and cameras of the Ratty Graphics Protocol.
    ratty: ratty::Ratty,
    /// The read or decode the output waits for, where the owner defers them.
    loads: loads::Loads,
}

/// The owner's loader, which `Debug` shows only as there or not.
#[derive(Default)]
struct GraphicsLoader(Option<Arc<dyn crate::graphics::Loader>>);

impl std::fmt::Debug for GraphicsLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Some(loader)" } else { "None" })
    }
}

impl std::ops::Deref for GraphicsLoader {
    type Target = Option<Arc<dyn crate::graphics::Loader>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The cursor's shape as a program asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// A filled cell.
    Block,
    /// A line under the cell.
    Underline,
    /// A bar before the cell.
    Bar,
}

/// Tab stops every this many columns, until a program sets its own.
const TAB_WIDTH: usize = 8;

impl Terminal {
    /// A terminal of `size` that keeps `history` lines of history.
    pub fn new(size: Size, history: usize) -> Terminal {
        let size = Size {
            columns: size.columns.max(2),
            lines: size.lines.max(1),
        };
        Terminal {
            parser: Parser::new(),
            grid: Grid::new(size.lines, size.columns, history),
            inactive: Grid::new(size.lines, size.columns, 0),
            cursor: Cursor::default(),
            saved: Cursor::default(),
            inactive_cursor: Cursor::default(),
            inactive_saved: Cursor::default(),
            modes: Modes::default(),
            region: 0..size.lines,
            tabs: tab_stops(size.columns),
            active_charset: 0,
            styles: Styles::default(),
            preceding: None,
            title: None,
            events: Vec::new(),
            size,
            keyboard: Vec::new(),
            identity: "term-vt".into(),
            cursor_style_id: Some(StyleId(0)),
            compact_after: 0,
            marks: std::collections::VecDeque::new(),
            next_mark: 0,
            directory: None,
            colors: vec![None; colors::COUNT],
            base_colors: vec![(0, 0, 0); colors::COUNT],
            cursor_shape: None,
            clipboard_read: false,
            title_stack: Vec::new(),
            pending: notify::Pending::default(),
            records: status::Records::default(),
            graphics: crate::graphics::Graphics::new(),
            pruned_at: 0,
            anchored_from: 0,
            graphics_loader: GraphicsLoader::default(),
            iterm_parts: None,
            glossary: glyphs::Glossary::default(),
            glyph_serial: 0,
            glyph_bytes: 0,
            ratty: ratty::Ratty::default(),
            loads: loads::Loads::default(),
        }
    }

    /// Parses `bytes` of the program's output; while a load handed to the owner is outstanding, they wait with the
    /// rest of the output after it (`defer_loads`).
    pub fn advance(&mut self, bytes: &[u8]) {
        if self.loads.waiting() {
            return self.loads.hold(bytes);
        }
        let mut parser = std::mem::take(&mut self.parser);
        let taken = parser.advance(self, bytes);
        self.parser = parser;
        if taken < bytes.len() {
            self.loads.hold(&bytes[taken..]);
        }
        if self.grid.dropped != self.pruned_at {
            self.pruned_at = self.grid.dropped;
            if self.grid.dropped > self.anchored_from {
                self.anchored_from = self.prune_anchored();
            }
        }
    }

    /// Resizes to `size`, rewrapping the main screen's lines; the scrolling region resets to the whole screen.
    pub fn resize(&mut self, size: Size) {
        let size = Size {
            columns: size.columns.max(2),
            lines: size.lines.max(1),
        };
        if size == self.size {
            return;
        }
        let alt = self.modes.contains(Modes::ALT_SCREEN);
        let place = |cursor: &Cursor| crate::resize::Place {
            line: cursor.line,
            column: cursor.column,
            wrap_pending: cursor.wrap_pending,
        };
        // Every row gets a palette for the resize, so that rows of the screen and of the history can join when lines
        // rewrap; afterwards the screens' rows are numbered in a table started anew, which drops what they left.
        let styles = std::mem::take(&mut self.styles);
        for grid in [&mut self.grid, &mut self.inactive] {
            grid.history.freeze(&styles);
            grid.rows.each_mut().for_each(|row| row.detach(&styles));
        }
        let empty = |row: &Row, column: usize| is_empty_with(&styles, row, column);
        for (grid, cursor, saved, reflow) in [
            (&mut self.grid, &mut self.cursor, &mut self.saved, !alt),
            (
                &mut self.inactive,
                &mut self.inactive_cursor,
                &mut self.inactive_saved,
                alt,
            ),
        ] {
            let mut at = place(cursor);
            let mut saved_at = place(saved);
            grid.resize(
                reflow,
                (size.lines, size.columns),
                (&mut at, &mut saved_at),
                &empty,
                &styles,
            );
            cursor.line = at.line;
            cursor.column = at.column;
            cursor.wrap_pending = at.wrap_pending;
            saved.line = saved_at.line;
            saved.column = saved_at.column;
        }
        self.styles = Styles::default();
        self.cursor_style_id = None;
        self.compact_after = 0;
        for grid in [&mut self.grid, &mut self.inactive] {
            grid.rows.each_mut().for_each(|row| row.attach(&mut self.styles));
        }
        let old = self.tabs.len();
        self.tabs.resize(size.columns, false);
        for (column, tab) in self.tabs.iter_mut().enumerate().skip(old) {
            *tab = column % TAB_WIDTH == 0;
        }
        self.size = size;
        self.region = 0..size.lines;
        self.anchored_from = 0;
    }

    /// Has XTVERSION answer with `name` and `version` (E15).
    pub fn set_identity(&mut self, name: &str, version: &str) {
        self.identity = format!("{name} {version}");
    }

    /// Lets programs read the clipboard through OSC 52, which any program, also on a remote host, could misuse.
    pub fn allow_clipboard_read(&mut self, allowed: bool) {
        self.clipboard_read = allowed;
    }

    /// The cursor's shape and whether it blinks, as the program asked; none for the user's choice.
    pub fn cursor_shape(&self) -> Option<(CursorShape, bool)> {
        self.cursor_shape
    }

    /// The kitty keyboard protocol's flags in force.
    pub fn keyboard_protocol(&self) -> u16 {
        self.keyboard.last().copied().unwrap_or(0)
    }

    /// What happened since this was asked last.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The size.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The screen in use and its history.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The screen in use and its history, for scrolling the view.
    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// What a terminal's Clear command does: the view back to the live screen, with `above_cursor` the lines above
    /// the cursor's scrolled away so that its line is at the top, and the history forgotten; the program is not told.
    pub fn clear_for_user(&mut self, above_cursor: bool) {
        self.grid.display_offset = 0;
        let line = self.cursor.line;
        if above_cursor && line > 0 {
            self.scroll_up(line);
            self.move_up(line);
        }
        self.grid.clear_history();
    }

    /// The cursor.
    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    /// The modes the program set.
    pub fn modes(&self) -> Modes {
        self.modes
    }

    /// The title the program set last.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Hands the graphics protocols what reads files and decodes image formats (E27).
    pub fn set_graphics_loader(&mut self, loader: Arc<dyn crate::graphics::Loader>) {
        self.graphics_loader = GraphicsLoader(Some(loader));
    }

    /// Tells the graphics protocols how large a cell is drawn, in pixels.
    pub fn set_cell_pixels(&mut self, width: u32, height: u32) {
        self.graphics.cell = (width.max(1), height.max(1));
    }

    /// The style numbered `id` in the screens' table; a row of the history numbers its cells in its own palette,
    /// which `cell_style` reads.
    pub fn style(&self, id: StyleId) -> Style {
        self.styles.get(id)
    }

    /// The style of a cell of `row` numbered `id`, wherever the row came from: screen or history.
    pub fn cell_style(&self, row: &Row, id: StyleId) -> Style {
        row.style(id, &self.styles)
    }

    /// The number of `style`, compacting the table when it is full; the default style while a table that is still
    /// full after compacting waits for a screen of rows to be written anew, as only that frees styles.
    fn style_id(&mut self, style: Style) -> StyleId {
        if let Some(id) = self.styles.intern(style) {
            return id;
        }
        let written = self.grid.rows_written() + self.inactive.rows_written();
        if written >= self.compact_after {
            self.compact_styles();
            self.compact_after = if self.styles.len() > STYLES_CROWDED {
                written + self.grid.lines() as u64
            } else {
                0
            };
        }
        self.styles.intern(style).unwrap_or_default()
    }

    /// Keeps only the styles a cell of the screens still uses, and renumbers those cells; the history's pages get
    /// tables of their own first, so this costs a pass over the screens and the pages written since the last time,
    /// however long the history is.
    fn compact_styles(&mut self) {
        self.cursor_style_id = None;
        self.grid.history.freeze(&self.styles);
        self.inactive.history.freeze(&self.styles);
        let mut used = vec![false; self.styles.len()];
        for row in self.grid.rows.iter().chain(self.inactive.rows.iter()) {
            if row.has_palette() {
                continue;
            }
            for cell in &row.cells {
                used[usize::from(cell.style.0)] = true;
            }
            let (_, tail) = row.stored();
            used[usize::from(tail.0)] = true;
        }
        let (styles, map) = self.styles.compact(&used);
        let renumber = |row: &mut Row| {
            if !row.has_palette() {
                row.renumber_styles(&map);
            }
        };
        self.grid.rows.each_mut().for_each(renumber);
        self.inactive.rows.each_mut().for_each(renumber);
        self.styles = styles;
    }

    /// Packs up to `most` of the history's older rows (F8), keeping the newest and those in view open; how many it
    /// packed, 0 once nothing is left to pack.
    pub fn pack_history(&mut self, most: usize) -> usize {
        let keep = (self.grid.display_offset + self.grid.lines()).max(OPEN_ROWS);
        self.grid.history.pack(keep, most)
    }

    /// The style id of a blank cell in the cursor's background, as erasing leaves it.
    fn blank(&mut self) -> StyleId {
        let bg = self.cursor.style.bg;
        if bg == Color::BACKGROUND {
            return StyleId(0);
        }
        self.style_id(Style::blank(bg))
    }

    /// Whether cell `column` of `row` holds nothing worth keeping when the screen is cleared.
    fn is_empty(&self, row: &Row, column: usize) -> bool {
        is_empty_with(&self.styles, row, column)
    }
}

/// Whether cell `column` of `row` holds nothing worth keeping, as Alacritty's `Cell::is_empty` decides.
fn is_empty_with(styles: &Styles, row: &Row, column: usize) -> bool {
    use crate::cell::CellFlags;
    use crate::style::Attrs;
    {
        let cell = &row.cells[column];
        let style = row.style(cell.style, styles);
        (cell.c == ' ' || cell.c == '\t')
            && style.bg == Color::BACKGROUND
            && style.fg == Color::FOREGROUND
            && !style.attrs.contains(Attrs::INVERSE)
            && style.attrs.0 & (Attrs::UNDERLINES.0 | Attrs::STRIKE.0) == 0
            && !cell.flags.intersects(CellFlags(
                CellFlags::WRAPPED.0 | CellFlags::WIDE_SPACER.0 | CellFlags::LEADING_WIDE_SPACER.0,
            ))
            && row
                .extra(column)
                .is_none_or(|extra| extra.zero_width.is_empty() && extra.image.is_none())
    }
}

/// Tab stops every `TAB_WIDTH` columns.
fn tab_stops(columns: usize) -> Vec<bool> {
    (0..columns).map(|column| column % TAB_WIDTH == 0).collect()
}
