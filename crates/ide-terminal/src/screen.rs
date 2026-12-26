//! The session's screen on the terminal's own core (E4): what it shows as a `Snapshot`, the selection, scrolling and
//! input modes, taken from `ide_vt`.

use ide_vt::Terminal;
use ide_vt::cell::CellFlags as VtFlags;
use ide_vt::color::Color;
use ide_vt::selection::{Anchor, Kind, Selection, Side};
use ide_vt::style::Attrs;
use ide_vt::term::{CursorShape as VtShape, Modes};

use crate::input::InputModes;
use crate::shown::{CellSide, Scroll, SelectionKind};
use crate::snapshot::{CellFlags, Cursor, CursorShape, Highlight, Palette, Point, Rgb, Snapshot};

mod blocks;
mod drawn;
mod fold;
mod prompt;
pub(crate) mod search;
mod styled;

/// After a panic halfway through changing the screen, the selection and the search's matches may name cells that no
/// longer hold what they did, and a synchronized update may never end; they go.
impl crate::screen_lock::Repair for Own {
    fn repair(&mut self) {
        self.selection = None;
        self.find.forget_matches();
        self.sync_since = None;
    }
}

/// The own core with what the session adds around it.
#[derive(Debug)]
pub(crate) struct Own {
    pub(crate) terminal: Terminal,
    pub(crate) selection: Option<Selection>,
    /// When the program began a synchronized update (mode 2026) that has not ended.
    pub(crate) sync_since: Option<std::time::Instant>,
    /// The owner shows the terminal; one nobody said so of, as on a server, is not shown.
    pub(crate) on_screen: bool,
    pub(crate) find: search::Find,
    /// Counts the changes of size, after each of which a row may have another number.
    pub(crate) resizes: u64,
    /// The command blocks and which of them are collapsed.
    pub(crate) blocks: blocks::Blocks,
    /// The input field stands in for the live prompt, which the view then leaves out.
    pub(crate) hide_prompt: bool,
    /// The rows of the last snapshot, for the next to share.
    drawn: drawn::Drawn,
}

impl Own {
    pub(crate) fn new(terminal: Terminal) -> Own {
        Own {
            terminal,
            selection: None,
            sync_since: None,
            on_screen: false,
            find: search::Find::default(),
            resizes: 0,
            blocks: blocks::Blocks::default(),
            hide_prompt: false,
            drawn: drawn::Drawn::default(),
        }
    }

    /// Ends a synchronized update that held the screen as long as one may; without the mode off as well, the
    /// program's next output would be held back anew.
    pub(crate) fn end_synchronized_update(&mut self) {
        self.sync_since = None;
        self.terminal.end_synchronized_update();
    }

    /// When the next frame of an animation is due; none while nobody sees it.
    pub(crate) fn next_animation(&self) -> Option<std::time::Instant> {
        self.on_screen.then(|| self.terminal.next_animation()).flatten()
    }

    /// Takes a new size; the selection and the search's matches go with the old one, as the rows wrap anew.
    pub(crate) fn resize(&mut self, size: ide_vt::Size) {
        let dimensions = |terminal: &Terminal| (terminal.grid().columns(), terminal.grid().lines());
        let before = dimensions(&self.terminal);
        self.terminal.resize(size);
        self.resizes += 1;
        if dimensions(&self.terminal) != before {
            self.selection = None;
            self.find.forget_matches();
        }
    }

    fn colour(&self, palette: &Palette, index: usize) -> Rgb {
        if let Some(Some((r, g, b))) = self.terminal.color_changes().get(index) {
            return Rgb::new(*r, *g, *b);
        }
        match index {
            0..=255 => palette.indexed(u8::try_from(index).unwrap_or(0)),
            ide_vt::term::colors::FOREGROUND => palette.foreground,
            ide_vt::term::colors::BACKGROUND => palette.background,
            _ => palette.cursor.unwrap_or(palette.foreground),
        }
    }

    fn foreground(&self, palette: &Palette, color: Color, attrs: Attrs) -> Rgb {
        let bold = attrs.contains(Attrs::BOLD) && palette.bold_is_bright;
        let dim = attrs.contains(Attrs::DIM);
        let index = |i: usize| self.colour(palette, i);
        match color {
            Color::Rgb(r, g, b) => {
                let rgb = Rgb::new(r, g, b);
                if dim { rgb.dim() } else { rgb }
            }
            Color::Named(256) | Color::Named(258..) => {
                let rgb = index(ide_vt::term::colors::FOREGROUND);
                if dim { rgb.dim() } else { rgb }
            }
            Color::Named(257) => index(ide_vt::term::colors::BACKGROUND),
            Color::Named(n @ 0..=15) => {
                let n = usize::from(n);
                match n {
                    0..=7 if dim => index(n).dim(),
                    8..=15 if dim => index(n - 8),
                    0..=7 if bold => index(n + 8),
                    _ => index(n),
                }
            }
            Color::Indexed(n @ 0..=15) => {
                let n = usize::from(n);
                match n {
                    0..=7 if dim => index(n).dim(),
                    8..=15 if dim => index(n - 8),
                    0..=7 if bold => index(n + 8),
                    _ => index(n),
                }
            }
            Color::Indexed(i) => index(usize::from(i)),
            Color::Named(n) => index(usize::from(n).min(255)),
        }
    }

    fn background(&self, palette: &Palette, color: Color) -> Rgb {
        match color {
            Color::Rgb(r, g, b) => Rgb::new(r, g, b),
            Color::Named(257) => self.colour(palette, ide_vt::term::colors::BACKGROUND),
            Color::Named(256) => self.colour(palette, ide_vt::term::colors::FOREGROUND),
            Color::Named(n) => self.colour(palette, usize::from(n).min(255)),
            Color::Indexed(i) => self.colour(palette, usize::from(i)),
        }
    }

    /// The visible screen at this moment.
    pub(crate) fn snapshot(&mut self, palette: &Palette) -> Snapshot {
        let shown = self.shown_lines();
        let rows = self.draw_rows(palette, shown.as_deref());
        let terminal = &self.terminal;
        let grid = terminal.grid();
        let size = terminal.size();
        let cursor = terminal.cursor();
        let offset = grid.display_offset();
        let line = self.cursor_view_line(shown.as_deref(), cursor.line + offset);
        let (shape, blinking) = match terminal.cursor_shape() {
            Some((VtShape::Block, blink)) => (CursorShape::Block, blink),
            Some((VtShape::Underline, blink)) => (CursorShape::Underline, blink),
            Some((VtShape::Bar, blink)) => (CursorShape::Beam, blink),
            None => (CursorShape::Block, false),
        };
        let wide = grid
            .rows()
            .get(cursor.line)
            .and_then(|row| row.cells.get(cursor.column))
            .is_some_and(|cell| cell.flags.contains(VtFlags::WIDE));
        Snapshot {
            columns: size.columns,
            lines: size.lines,
            rows,
            cursor: Cursor {
                point: Point {
                    line: line.min(size.lines - 1),
                    column: cursor.column,
                },
                shape,
                visible: terminal.modes().contains(Modes::SHOW_CURSOR) && line < size.lines,
                blinking,
                wide,
            },
            selection: self.highlight(),
            display_offset: offset,
            history: grid.history().len(),
            background: self.colour(palette, ide_vt::term::colors::BACKGROUND),
            modes: self.input_modes(),
            images: crate::snapshot::Images(terminal.visible_images()),
            glyphs: crate::snapshot::Glyphs(terminal.glossary().clone()),
            objects: crate::snapshot::Objects(terminal.visible_objects()),
            camera: crate::snapshot::Viewpoint(terminal.camera()),
        }
    }

    fn highlight(&self) -> Option<Highlight> {
        if let Some(shown) = self.shown_lines() {
            return self.folded_highlight(&shown);
        }
        let selection = self.selection.as_ref()?;
        let grid = self.terminal.grid();
        let (first, last) = selection.range(grid)?;
        let top = grid.global_of_view(0);
        let bottom = top + grid.lines() as u64 - 1;
        if last.line < top || first.line > bottom {
            return None;
        }
        let point = |anchor: Anchor, clamp_start: bool| {
            if anchor.line < top {
                return Point { line: 0, column: 0 };
            }
            if anchor.line > bottom {
                return Point {
                    line: grid.lines() - 1,
                    column: grid.columns() - 1,
                };
            }
            let _ = clamp_start;
            Point {
                line: usize::try_from(anchor.line - top).unwrap_or(0),
                column: anchor.column,
            }
        };
        Some(Highlight {
            start: point(first, true),
            end: point(last, false),
            block: selection.kind == Kind::Block,
        })
    }

    pub(crate) fn input_modes(&self) -> InputModes {
        InputModes::of(&self.terminal)
    }

    pub(crate) fn visible_text(&self) -> Vec<String> {
        let grid = self.terminal.grid();
        let shown = self.shown_lines();
        (0..grid.lines())
            .map(|line| {
                let row = match &shown {
                    Some(_) => grid.row_global(self.global_of_view(shown.as_deref(), line)),
                    None => grid.view_row(line),
                };
                let mut text = row.map(|row| row.text()).unwrap_or_default();
                text.truncate(text.trim_end().len());
                text
            })
            .collect()
    }

    pub(crate) fn scroll(&mut self, scroll: Scroll) {
        if self.scroll_folded(scroll) {
            return;
        }
        let lines = isize::try_from(self.terminal.size().lines).unwrap_or(1);
        let grid = self.terminal.grid_mut();
        match scroll {
            Scroll::Lines(delta) => grid.scroll_view(isize::try_from(delta).unwrap_or(0)),
            Scroll::PageUp => grid.scroll_view(lines),
            Scroll::PageDown => grid.scroll_view(-lines),
            Scroll::Top => grid.scroll_view(isize::MAX / 2),
            Scroll::Bottom => grid.set_display_offset(0),
        }
    }

    fn anchor(&self, point: Point) -> Anchor {
        let grid = self.terminal.grid();
        Anchor {
            line: self.global_of_view(self.shown_lines().as_deref(), point.line),
            column: point.column.min(grid.columns() - 1),
        }
    }

    pub(crate) fn select(&mut self, kind: SelectionKind, point: Point, side: CellSide) {
        let kind = match kind {
            SelectionKind::Simple => Kind::Simple,
            SelectionKind::Block => Kind::Block,
            SelectionKind::Word => Kind::Word,
            SelectionKind::Line => Kind::Line,
        };
        let at = (self.anchor(point), side_of(side));
        self.selection = Some(Selection {
            kind,
            start: at,
            end: at,
        });
    }

    pub(crate) fn extend_selection(&mut self, point: Point, side: CellSide) {
        let at = (self.anchor(point), side_of(side));
        if let Some(selection) = self.selection.as_mut() {
            selection.end = at;
        }
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        self.selection.as_ref()?.text(self.terminal.grid())
    }
}

fn side_of(side: CellSide) -> Side {
    match side {
        CellSide::Left => Side::Left,
        CellSide::Right => Side::Right,
    }
}

fn flags(cell: VtFlags, attrs: Attrs) -> CellFlags {
    let mut bits = CellFlags::default();
    let pairs = [
        (attrs.contains(Attrs::BOLD), CellFlags::BOLD),
        (attrs.contains(Attrs::ITALIC), CellFlags::ITALIC),
        (attrs.contains(Attrs::DIM), CellFlags::DIM),
        (attrs.contains(Attrs::UNDERLINE), CellFlags::UNDERLINE),
        (attrs.contains(Attrs::DOUBLE_UNDERLINE), CellFlags::DOUBLE_UNDERLINE),
        (attrs.contains(Attrs::UNDERCURL), CellFlags::UNDERCURL),
        (attrs.contains(Attrs::DOTTED_UNDERLINE), CellFlags::DOTTED_UNDERLINE),
        (attrs.contains(Attrs::DASHED_UNDERLINE), CellFlags::DASHED_UNDERLINE),
        (attrs.contains(Attrs::STRIKE), CellFlags::STRIKETHROUGH),
        (attrs.contains(Attrs::INVERSE), CellFlags::INVERSE),
        (attrs.contains(Attrs::HIDDEN), CellFlags::HIDDEN),
        (cell.contains(VtFlags::WIDE), CellFlags::WIDE),
        (
            cell.intersects(VtFlags(VtFlags::WIDE_SPACER.0 | VtFlags::LEADING_WIDE_SPACER.0)),
            CellFlags::WIDE_SPACER,
        ),
        (cell.contains(VtFlags::WRAPPED), CellFlags::WRAPPED),
    ];
    for (on, flag) in pairs {
        if on {
            bits.insert(flag);
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use ide_vt::{Size, Terminal};

    use super::Own;
    use crate::snapshot::Palette;

    #[test]
    fn an_image_placeholder_draws_neither_its_glyph_nor_its_diacritics() {
        let mut terminal = Terminal::new(Size { columns: 10, lines: 2 }, 0);
        terminal.advance("\u{10EEEE}\u{305}\u{30d}e\u{301}".as_bytes());
        let snapshot = Own::new(terminal).snapshot(&Palette::default());
        let cells = &snapshot.rows[0];
        assert_eq!((cells[0].ch, cells[0].zero_width.len()), (' ', 0));
        assert_eq!((cells[1].ch, cells[1].zero_width.clone()), ('e', vec!['\u{301}']));
    }

    #[test]
    fn a_screen_a_panic_left_halfway_forgets_what_pointed_into_it() {
        let screen = crate::screen_lock::FairMutex::new(Own::new(Terminal::new(Size { columns: 10, lines: 2 }, 0)));
        std::thread::scope(|scope| {
            let halfway = scope.spawn(|| {
                let mut own = screen.lock();
                own.sync_since = Some(std::time::Instant::now());
                own.hide_prompt = true;
                panic!("halfway through a batch");
            });
            assert!(halfway.join().is_err());
        });
        let own = screen.lock();
        assert_eq!(own.sync_since, None);
        assert!(own.hide_prompt, "what does not point into the screen stays");
    }

    #[test]
    fn a_frame_reads_as_the_same_text_as_the_screen() {
        let mut terminal = Terminal::new(Size { columns: 10, lines: 3 }, 0);
        terminal.advance("日本x  \r\ne\u{301}\x1b[31m red\x1b[m\r\n\x1b[5C12345".as_bytes());
        let mut own = Own::new(terminal);
        let text = own.visible_text();
        assert_eq!(text, ["日本x", "e\u{301} red", "     12345"]);
        assert_eq!(own.snapshot(&Palette::default()).visible_text(), text);
    }
}
