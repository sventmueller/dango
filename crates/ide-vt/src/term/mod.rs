//! The terminal of the VT core (E4): what the parsed output does to the screen, the alternate screen, the cursor
//! and its saved copy, the scrolling region, tab stops, modes and styles; and what it reports back to the program
//! and to its owner. Its behaviour follows `alacritty_terminal`, which the reference tests hold it to (E11).

mod blocks;
mod cells;
pub mod colors;
mod images;
pub(crate) mod iterm;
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
mod stacks;
pub mod status;
mod table;
mod tabs;

use std::sync::Arc;

pub use blocks::{Block, BlockState};
pub use ide_vt_shapes::glyph::Glossary;
use ide_vt_shapes::glyph::Registry;
pub use images::PLACEHOLDER;
pub use marks::{Mark, MarkKind, Shell, TypedLine};
pub use modes::Modes;

use crate::cell::{Link, Row};
use crate::color::Color;
use crate::grid::Grid;
use crate::parser::Parser;
use crate::style::{Style, StyleId, Styles};

/// How many open pages of older history rows output that does not pause leaves before they are packed.
const BACKLOG_PAGES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub columns: usize,
    /// Screen lines.
    pub lines: usize,
}

/// A character set of the four a terminal holds (G0 to G3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Charset {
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
    inactive: Inactive,
    cursor: Cursor,
    saved: Cursor,
    modes: Modes,
    /// The scrolling region, top line inclusive to bottom line exclusive.
    region: std::ops::Range<usize>,
    tabs: tabs::TabStops,
    active_charset: usize,
    table: table::Table,
    /// The last printed character, which REP repeats.
    preceding: Option<char>,
    titles: stacks::Titles,
    events: Outbox,
    size: Size,
    keyboard: stacks::Keyboard,
    /// What XTVERSION answers: the product's name and version.
    identity: String,
    /// Programs may read the clipboard through OSC 52.
    clipboard_read: bool,
    marks: marks::Marks,
    palette: colors::Palette,
    /// The cursor's shape and blinking the program asked for (DECSCUSR); none for the user's choice.
    cursor_shape: Option<(CursorShape, bool)>,
    notifications: notify::Notifications,
    records: status::Records,
    graphics: crate::graphics::Graphics,
    /// A transmission of kitty's protocol in chunks that is not complete yet.
    transmission: Option<kitty::Loading>,
    /// An iTerm2 file whose parts are still coming.
    file_parts: Option<iterm::Parts>,
    anchors: images::Anchors,
    loads: loads::Loads,
    glyphs: Registry,
    ratty: ratty::Ratty,
}

/// The screen not in use: the alternate while the main one shows, and the other way round, with the cursor, saved
/// cursor and keyboard flags it keeps for itself.
#[derive(Debug)]
struct Inactive {
    grid: Grid,
    cursor: Cursor,
    saved: Cursor,
    keyboard: stacks::Keyboard,
}

/// What the terminal has to tell its owner, oldest first.
#[derive(Debug, Default)]
struct Outbox(Vec<Event>);

impl Outbox {
    fn push(&mut self, event: Event) {
        self.0.push(event);
    }

    /// Bytes for the program, such as the answer to a question.
    fn reply(&mut self, text: String) {
        self.0.push(Event::Reply(text.into_bytes()));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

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
            inactive: Inactive {
                grid: Grid::new(size.lines, size.columns, 0),
                cursor: Cursor::default(),
                saved: Cursor::default(),
                keyboard: stacks::Keyboard::default(),
            },
            cursor: Cursor::default(),
            saved: Cursor::default(),
            modes: Modes::default(),
            region: 0..size.lines,
            tabs: tabs::TabStops::new(size.columns),
            active_charset: 0,
            table: table::Table::default(),
            preceding: None,
            titles: stacks::Titles::default(),
            events: Outbox::default(),
            size,
            keyboard: stacks::Keyboard::default(),
            identity: "ide-vt".into(),
            clipboard_read: false,
            marks: marks::Marks::default(),
            palette: colors::Palette::default(),
            cursor_shape: None,
            notifications: notify::Notifications::default(),
            records: status::Records::default(),
            graphics: crate::graphics::Graphics::new(),
            transmission: None,
            file_parts: None,
            anchors: images::Anchors::default(),
            loads: loads::Loads::default(),
            glyphs: Registry::default(),
            ratty: ratty::Ratty::default(),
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
        let screen = self.modes.screen();
        self.anchors
            .prune(&self.grid, screen, &mut self.graphics, &mut self.ratty);
        self.graphics.keep_budget();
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
        let styles = self.table.restart();
        for grid in [&mut self.grid, &mut self.inactive.grid] {
            grid.freeze_history(&styles);
            grid.rows_mut().for_each(|row| row.detach(&styles));
        }
        let empty = |row: &Row, column: usize| is_empty_with(&styles, row, column);
        let inactive = &mut self.inactive;
        for (grid, cursor, saved, reflow) in [
            (&mut self.grid, &mut self.cursor, &mut self.saved, !alt),
            (&mut inactive.grid, &mut inactive.cursor, &mut inactive.saved, alt),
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
        for grid in [&mut self.grid, &mut self.inactive.grid] {
            grid.rows_mut().for_each(|row| self.table.attach(row));
        }
        self.tabs.resize(size.columns);
        self.size = size;
        self.region = 0..size.lines;
        self.anchors.forget();
    }

    /// Has XTVERSION answer with `name` and `version`.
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

    /// The glyphs registered in this session.
    pub fn glossary(&self) -> &Glossary {
        self.glyphs.glossary()
    }

    /// The kitty keyboard protocol's flags in force.
    pub fn keyboard_protocol(&self) -> u16 {
        self.keyboard.flags()
    }

    /// What happened since this was asked last.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events.0)
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// The screen in use and its history.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The bytes the histories of both screens take, as `History::bytes` counts them.
    pub fn history_bytes(&self) -> usize {
        self.grid.history().bytes() + self.inactive.grid.history().bytes()
    }

    /// The screen in use and its history, for scrolling the view.
    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// What a terminal's Clear command does: the view back to the live screen, with `above_cursor` the lines above
    /// the cursor's scrolled away so that its line is at the top, and the history forgotten; the program is not told.
    pub fn clear_for_user(&mut self, above_cursor: bool) {
        self.grid.set_display_offset(0);
        let line = self.cursor.line;
        if above_cursor && line > 0 {
            self.scroll_up(line);
            self.cursor.up(line, &self.region);
        }
        self.grid.clear_history();
    }

    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    pub fn modes(&self) -> Modes {
        self.modes
    }

    /// Ends the synchronized update (mode 2026) the program began, as its owner does once the update lasted too long.
    pub fn end_synchronized_update(&mut self) {
        self.modes.remove(Modes::SYNC);
    }

    /// The title the program set last.
    pub fn title(&self) -> Option<&str> {
        self.titles.current()
    }

    /// Hands the graphics protocols what reads files and decodes image formats.
    pub fn set_graphics_loader(&mut self, loader: Arc<dyn crate::graphics::Loader>) {
        self.loads.set_loader(loader);
    }

    /// Makes the terminal keep its images within `budget`, which it shares with the owner's other terminals; `wake`
    /// makes the owner call `keep_image_budget` soon, from wherever it feeds the terminal.
    pub fn set_image_budget(&mut self, budget: &crate::graphics::ImageBudget, wake: crate::graphics::Waker) {
        self.graphics.share = Some(budget.join(wake));
        self.graphics.keep_budget();
    }

    /// Tells the shared image budget whether the terminal is on screen; one that is not gives up its images first.
    pub fn set_images_visible(&self, visible: bool) {
        if let Some(share) = &self.graphics.share {
            share.set_visible(visible);
        }
    }

    /// Gives up the images the shared budget asked for; whether any went, so the screen should be drawn again.
    pub fn keep_image_budget(&mut self) -> bool {
        self.graphics.keep_budget()
    }

    /// Tells the graphics protocols how large a cell is drawn, in pixels.
    pub fn set_cell_pixels(&mut self, width: u32, height: u32) {
        self.graphics.cell = (width.max(1), height.max(1));
    }

    /// The style numbered `id` in the screens' table; a row of the history numbers its cells in its own palette,
    /// which `cell_style` reads.
    pub fn style(&self, id: StyleId) -> Style {
        self.table.styles().get(id)
    }

    /// The style of a cell of `row` numbered `id`, wherever the row came from: screen or history.
    pub fn cell_style(&self, row: &Row, id: StyleId) -> Style {
        row.style(id, self.table.styles())
    }

    /// Packs up to `most` of the history's older rows, keeping the newest and those in view open; how many it packed, 0
    /// once nothing is left to pack.
    pub fn pack_history(&mut self, most: usize) -> usize {
        let keep = self.grid.open_rows(self.grid.lines());
        self.grid.pack_history(keep, most)
    }

    /// Packs up to `most` of the history's older rows as `pack_history` does once output that does not pause has left
    /// more than `BACKLOG_PAGES` pages of them open, so a flood keeps the history packed too; 0 while it has not.
    pub fn pack_backlog(&mut self, most: usize) -> usize {
        let keep = self.grid.open_rows(self.grid.lines());
        if self.grid.history().open_pages(keep) <= BACKLOG_PAGES {
            return 0;
        }
        self.grid.pack_history(keep, most)
    }

    /// The style id of a blank cell in the cursor's background, as erasing leaves it.
    fn blank(&mut self) -> StyleId {
        let bg = self.cursor.style.bg;
        if bg == Color::BACKGROUND {
            return StyleId(0);
        }
        self.table
            .id(Style::blank(bg), [&mut self.grid, &mut self.inactive.grid])
    }

    /// The cursor's style as a cell's style number, looked up once until the style changes.
    fn cursor_style(&mut self) -> StyleId {
        self.table
            .cursor(self.cursor.style, [&mut self.grid, &mut self.inactive.grid])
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
