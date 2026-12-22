//! The terminal's screen as the iPhone keeps it: its own emulator, cut into runs that are drawn alike.

use std::borrow::Cow;

use ide_keys::{InputModes, MouseAction, MouseButton, MouseEvent, MouseTracking, Wheel, encode_mouse, encode_wheel};
use ide_vt::cell::{CellFlags, Row};
use ide_vt::color::Color;
use ide_vt::style::{Attrs, Style};
use ide_vt::term::{Event, Modes};
use ide_vt::{Size, Terminal};

/// The rows of history the iPhone keeps.
const HISTORY: usize = 2000;
/// The largest screen taken from a server, which bounds what a broken one makes the app allocate.
const LARGEST: usize = 1000;

/// Cells next to each other that look alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) column: usize,
    /// How many columns it covers.
    pub(super) width: usize,
    pub(super) text: String,
    pub(super) style: Style,
}

impl Run {
    /// Its text as it is drawn: iOS shows symbols such as Claude's ⏺ as emoji unless U+FE0E asks for text.
    pub(super) fn glyphs(&self) -> Cow<'_, str> {
        let mut chars = self.text.chars();
        match (chars.next(), chars.next()) {
            (Some('\u{2190}'..='\u{2bff}'), None) if self.width == 1 => Cow::Owned(format!("{}\u{fe0e}", self.text)),
            _ => Cow::Borrowed(&self.text),
        }
    }
}

pub(super) struct Screen {
    terminal: Terminal,
    /// The size the terminal has where it runs.
    size: Size,
}

impl Screen {
    pub(super) fn new(columns: u16, rows: u16) -> Screen {
        let size = bounded(columns, rows);
        Screen {
            terminal: Terminal::new(size, HISTORY),
            size,
        }
    }

    /// Starts over, as when the stream begins anew with the terminal's history.
    pub(super) fn clear(&mut self) {
        self.terminal = Terminal::new(self.size, HISTORY);
    }

    /// Takes the program's output. What it asks the terminal is answered where it runs, never from here, so a view
    /// that reads the history again answers nothing twice.
    pub(super) fn take(&mut self, bytes: &[u8]) {
        self.terminal.advance(bytes);
        drop::<Vec<Event>>(self.terminal.take_events());
    }

    /// Shows `lines` alone, as they come over iCloud.
    pub(super) fn show_lines(&mut self, lines: &[String]) {
        let offset = self.offset();
        self.clear();
        self.take(lines.join("\r\n").as_bytes());
        self.scroll_to(offset);
    }

    pub(super) fn resize(&mut self, columns: u16, rows: u16) {
        self.size = bounded(columns, rows);
        self.terminal.resize(self.size);
    }

    pub(super) fn columns(&self) -> usize {
        self.size.columns
    }

    pub(super) fn rows(&self) -> usize {
        self.size.lines
    }

    pub(super) fn modes(&self) -> InputModes {
        InputModes::of(&self.terminal)
    }

    /// The program draws the whole screen or reads the wheel itself, so a swipe is its to answer.
    pub(super) fn scrolls_itself(&self) -> bool {
        let modes = self.modes();
        modes.alternate_screen || modes.mouse != MouseTracking::Off
    }

    /// How many rows of history lie above the screen.
    pub(super) fn history(&self) -> usize {
        self.terminal.grid().history().len()
    }

    /// How many rows of the history are scrolled into view.
    pub(super) fn offset(&self) -> usize {
        self.terminal.grid().display_offset()
    }

    pub(super) fn scroll_to(&mut self, offset: usize) {
        let offset = offset.min(self.history());
        self.terminal.grid_mut().set_display_offset(offset);
    }

    /// What `lines` of the wheel, positive towards older output, send over the cell at `line` and `column`.
    pub(super) fn wheel(&self, lines: i32, line: usize, column: usize) -> Vec<u8> {
        match encode_wheel(lines, line, column, ide_keys::Modifiers::default(), &self.modes()) {
            Wheel::Send(bytes) => bytes,
            Wheel::Scroll(_) => Vec::new(),
        }
    }

    /// What a tap on the cell at `line` and `column` sends; nothing to a program that reads no mouse.
    pub(super) fn click(&self, line: usize, column: usize) -> Vec<u8> {
        let modes = self.modes();
        let event = |action| MouseEvent {
            action,
            line,
            column,
            modifiers: ide_keys::Modifiers::default(),
        };
        [
            MouseAction::Press(MouseButton::Left),
            MouseAction::Release(MouseButton::Left),
        ]
        .into_iter()
        .filter_map(|action| encode_mouse(&event(action), &modes))
        .flatten()
        .collect()
    }

    /// The runs of row `line` of what is in view.
    pub(super) fn runs(&self, line: usize) -> Vec<Run> {
        let Some(row) = self.terminal.grid().view_row(line) else {
            return Vec::new();
        };
        runs(&row, |id| self.terminal.cell_style(&row, id))
    }

    /// Where the cursor shows, by line and column; `None` while it is hidden or scrolled away.
    pub(super) fn cursor(&self) -> Option<(usize, usize)> {
        if !self.terminal.modes().contains(Modes::SHOW_CURSOR) || self.offset() > 0 {
            return None;
        }
        let cursor = self.terminal.cursor();
        Some((cursor.line, cursor.column.min(self.size.columns - 1)))
    }

    /// The text in view, a line per row without the blanks at its end.
    pub(super) fn text(&self) -> String {
        let rows = (0..self.size.lines).filter_map(|line| self.terminal.grid().view_row(line));
        let lines: Vec<String> = rows.map(|row| row.text().trim_end().to_owned()).collect();
        lines.join("\n").trim_end().to_owned()
    }
}

fn bounded(columns: u16, rows: u16) -> Size {
    Size {
        columns: usize::from(columns).clamp(2, LARGEST),
        lines: usize::from(rows).clamp(1, LARGEST),
    }
}

/// `row` in runs of one style; a character that may be wider than its cell stands alone, so what follows keeps its
/// column.
fn runs(row: &Row, style: impl Fn(ide_vt::style::StyleId) -> Style) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut alone = false;
    for (column, cell) in row.cells.iter().enumerate() {
        if cell.flags.intersects(CellFlags::WIDE_SPACER) {
            continue;
        }
        let width = if cell.flags.contains(CellFlags::WIDE) { 2 } else { 1 };
        let style = style(cell.style);
        let extra = (cell.flags.contains(CellFlags::EXTRA))
            .then(|| row.extra(column))
            .flatten()
            .map(|extra| &*extra.zero_width)
            .unwrap_or_default();
        let single = !cell.c.is_ascii() || !extra.is_empty();
        match runs.last_mut() {
            Some(last) if !single && !alone && last.style == style => {
                last.width += width;
                last.text.push(cell.c);
            }
            _ => runs.push(Run {
                column,
                width,
                text: format!("{}{extra}", cell.c),
                style,
            }),
        }
        alone = single;
    }
    runs.retain(|run| !is_nothing(run));
    runs
}

/// Whether drawing `run` leaves no trace.
fn is_nothing(run: &Run) -> bool {
    let marked = Attrs(Attrs::INVERSE.0 | Attrs::UNDERLINES.0 | Attrs::STRIKE.0);
    run.text.bytes().all(|byte| byte == b' ') && run.style.bg == Color::BACKGROUND && run.style.attrs.0 & marked.0 == 0
}

/// Red, green and blue.
pub(super) type Rgb = (u8, u8, u8);

/// The 16 ANSI colours on a light and on a dark background, each readable there.
const LIGHT: [Rgb; 16] = [
    (0x1c, 0x1c, 0x1e),
    (0xc4, 0x1a, 0x16),
    (0x1a, 0x7f, 0x37),
    (0x8a, 0x61, 0x00),
    (0x0a, 0x5c, 0xc2),
    (0x97, 0x2f, 0xa8),
    (0x0b, 0x75, 0x85),
    (0x6e, 0x6e, 0x73),
    (0x5a, 0x5a, 0x5f),
    (0xd7, 0x2c, 0x27),
    (0x1f, 0x8f, 0x40),
    (0x9a, 0x6d, 0x00),
    (0x1d, 0x6f, 0xdb),
    (0xa9, 0x3f, 0xbb),
    (0x0e, 0x84, 0x96),
    (0x8e, 0x8e, 0x93),
];
const DARK: [Rgb; 16] = [
    (0x3a, 0x3a, 0x3c),
    (0xff, 0x6b, 0x62),
    (0x4c, 0xd2, 0x64),
    (0xf5, 0xc5, 0x42),
    (0x5e, 0xa8, 0xff),
    (0xd9, 0x8c, 0xf0),
    (0x5a, 0xd1, 0xe0),
    (0xd1, 0xd1, 0xd6),
    (0x8e, 0x8e, 0x93),
    (0xff, 0x8a, 0x82),
    (0x74, 0xe0, 0x86),
    (0xff, 0xd6, 0x66),
    (0x85, 0xbf, 0xff),
    (0xe5, 0xa8, 0xf7),
    (0x86, 0xe0, 0xeb),
    (0xff, 0xff, 0xff),
];

/// What `colour` is on a `dark` background, `None` for one of the defaults, which are the system's.
pub(super) fn rgb(colour: Color, dark: bool) -> Option<Rgb> {
    let named = if dark { &DARK } else { &LIGHT };
    match colour {
        Color::Named(index) => named.get(usize::from(index)).copied(),
        Color::Rgb(r, g, b) => Some((r, g, b)),
        Color::Indexed(index @ 0..16) => named.get(usize::from(index)).copied(),
        Color::Indexed(index @ 16..232) => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
            let index = index - 16;
            Some((level(index / 36), level(index / 6 % 6), level(index % 6)))
        }
        Color::Indexed(index) => {
            let grey = 8 + 10 * (index - 232);
            Some((grey, grey, grey))
        }
    }
}

/// The least contrast of text, what WCAG and Apple ask of text up to 17 points.
const CONTRAST: f64 = 4.5;

/// `text` darker or lighter until it is readable on `back`, as programs pick their colours for the background of the
/// computer; one that is as good as the background stays, which hides text on purpose.
pub(super) fn readable(text: Rgb, back: Rgb) -> Rgb {
    let (own, below) = (luminance(text), luminance(back));
    if contrast(own, below) < 1.05 {
        return text;
    }
    let end = if below > 0.18 { 0.0 } else { 255.0 };
    let mixed = |part: f64| {
        let mix = |channel: u8| to_channel(f64::from(channel) * (1.0 - part) + end * part);
        (mix(text.0), mix(text.1), mix(text.2))
    };
    (0..10)
        .map(|step| mixed(f64::from(step) / 10.0))
        .find(|colour| contrast(luminance(*colour), below) >= CONTRAST)
        .unwrap_or_else(|| mixed(1.0))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the type's range"
)]
fn to_channel(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// `text` paler, as dim text shows on `back`.
pub(super) fn dimmed(text: Rgb, back: Rgb) -> Rgb {
    let mix = |text: u8, back: u8| to_channel(f64::from(text) * 0.6 + f64::from(back) * 0.4);
    (mix(text.0, back.0), mix(text.1, back.1), mix(text.2, back.2))
}

#[cfg(test)]
pub(super) fn contrast_of(text: Rgb, back: Rgb) -> f64 {
    contrast(luminance(text), luminance(back))
}

fn contrast(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance((r, g, b): Rgb) -> f64 {
    let linear = |channel: u8| {
        let part = f64::from(channel) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}
