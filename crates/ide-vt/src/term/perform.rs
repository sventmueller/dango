//! The parser's actions, carried out on the terminal the way `vte`'s ANSI handler maps them for
//! `alacritty_terminal`, which the reference tests hold the core to (E11).

use std::sync::Arc;

use super::{Charset, Event, Modes, Terminal};
use crate::cell::Link;
use crate::parser::{Params, Perform};

impl Perform for Terminal {
    fn print(&mut self, c: char) {
        self.input(c);
        self.preceding = Some(c);
    }

    fn print_chars(&mut self, run: &[char]) {
        self.input_chars(run);
        if let Some(&last) = run.last() {
            self.preceding = Some(last);
        }
    }

    fn print_ascii(&mut self, run: &[u8]) {
        self.input_ascii(run);
        if let Some(&last) = run.last() {
            self.preceding = Some(char::from(last));
        }
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x09 => self.put_tab(1),
            0x08 => self.cursor.backspace(),
            0x0d => self.cursor.carriage_return(),
            0x0a..=0x0c => {
                self.linefeed();
                if self.modes.contains(Modes::LINE_FEED_NEW_LINE) {
                    self.cursor.carriage_return();
                }
            }
            0x07 => self.events.push(Event::Bell),
            0x0f => self.active_charset = 0,
            0x0e => self.active_charset = 1,
            _ => {}
        }
    }

    fn csi(&mut self, params: &Params, intermediates: &[u8], private: Option<u8>, action: u8) {
        let first = |default: u16| params.or(0, default);
        let count = |default: u16| usize::from(params.or(0, default));
        let last_column = self.last_column();
        match (action, private, intermediates) {
            (b'@', None, []) => self.insert_blank(count(1)),
            (b'A', None, []) => self.cursor.up(count(1), &self.region),
            (b'B', None, []) => self.cursor.down(count(1), &self.region, self.size.lines),
            (b'e', None, []) => self.move_down_absolute(count(1)),
            (b'b', None, []) => self.repeat_preceding(first(1)),
            (b'C' | b'a', None, []) => self.cursor.forward(count(1), last_column),
            (b'c', None | Some(b'>'), []) if params.or(0, 0) == 0 => self.events.reply(identity(private).into()),
            (b'D', None, []) => self.cursor.backward(count(1)),
            (b'd', None, []) => self.goto(i64::from(first(1)) - 1, self.cursor.column),
            (b'E', None, []) => {
                self.cursor.down(count(1), &self.region, self.size.lines);
                self.cursor.carriage_return();
            }
            (b'F', None, []) => {
                self.cursor.up(count(1), &self.region);
                self.cursor.carriage_return();
            }
            (b'G' | b'`', None, []) => self.cursor.move_to_column(count(1) - 1, last_column),
            (b'g', None, []) => match params.or(0, 0) {
                0 => self.tabs.set(self.cursor.column, false),
                3 => self.tabs.clear_all(),
                _ => {}
            },
            (b'H' | b'f', None, []) => {
                let line = i64::from(params.or(0, 1)) - 1;
                let column = usize::from(params.or(1, 1)) - 1;
                self.goto(line, column);
            }
            (b'h' | b'l', None, []) => {
                for mode in params.iter().filter_map(|p| Modes::ansi(p[0])) {
                    self.modes.set(mode, action == b'h');
                }
            }
            (b'h' | b'l', Some(b'?'), []) => params.iter().for_each(|p| self.set_private_mode(p[0], action == b'h')),
            (b'I', None, []) => self.cursor.column = self.tabs.forward(self.cursor.column, first(1)),
            (b'J', None, []) => self.clear_screen(params.or(0, 0)),
            (b'K', None, []) => self.clear_line(params.or(0, 0)),
            (b'L', None, []) => self.insert_blank_lines(count(1)),
            (b'M', None, []) => self.delete_lines(count(1)),
            (b'm', None, []) => {
                super::sgr::apply(&mut self.cursor.style, params);
                self.table.forget_cursor();
            }
            (b'n', None, []) => {
                if let Some(answer) = device_status(params.or(0, 0), &self.cursor) {
                    self.events.reply(answer);
                }
            }
            (b'P', None, []) => self.delete_chars(count(1)),
            (b'q', None, [b' ']) => {
                self.cursor_shape = match params.or(0, 0) {
                    1 | 2 => Some((super::CursorShape::Block, params.or(0, 0) == 1)),
                    3 | 4 => Some((super::CursorShape::Underline, params.or(0, 0) == 3)),
                    5 | 6 => Some((super::CursorShape::Bar, params.or(0, 0) == 5)),
                    _ => None,
                };
            }
            // XTVERSION, which programs ask instead of trusting `TERM_PROGRAM` (E15).
            (b'q', Some(b'>'), []) => self.events.reply(format!("\x1bP>|{}\x1b\\", self.identity)),
            (b'r', None, []) => {
                let top = usize::from(params.or(0, 1));
                let bottom = params
                    .get(1)
                    .and_then(|p| p.first())
                    .map(|&b| usize::from(b))
                    .filter(|&b| b != 0);
                self.set_scrolling_region(top, bottom);
            }
            (b'S', None, []) => self.scroll_up(count(1)),
            (b'S', Some(b'?'), []) => self
                .events
                .reply(super::sixel::attributes(params.or(0, 0), params.or(1, 0))),
            (b's', None, []) => self.save_cursor(),
            (b'T', None, []) => self.scroll_down(count(1)),
            (b'u', None, []) => self.restore_cursor(),
            (b'u', Some(b'?'), []) => self.events.reply(format!("\x1b[?{}u", self.keyboard.flags())),
            (b'u', Some(b'>'), []) => self.keyboard.push(params.or(0, 0)),
            (b'u', Some(b'<'), []) => self.keyboard.pop(count(1)),
            (b'u', Some(b'='), []) => self.keyboard.set(params.or(0, 0), params.or(1, 1)),
            (b'X', None, []) => self.erase_chars(count(1)),
            (b'Z', None, []) => self.cursor.column = self.tabs.backward(self.cursor.column, first(1)),
            _ => self.csi_report(params, intermediates, private, action),
        }
    }

    fn esc(&mut self, intermediates: &[u8], byte: u8) {
        let charset = |intermediates: &[u8]| match intermediates {
            [b'('] => Some(0),
            [b')'] => Some(1),
            [b'*'] => Some(2),
            [b'+'] => Some(3),
            _ => None,
        };
        match (byte, intermediates) {
            (b'B', slot) => {
                if let Some(index) = charset(slot) {
                    self.cursor.charsets[index] = Charset::Ascii;
                }
            }
            (b'0', slot) => {
                if let Some(index) = charset(slot) {
                    self.cursor.charsets[index] = Charset::LineDrawing;
                }
            }
            (b'D', []) => self.linefeed(),
            (b'E', []) => {
                self.linefeed();
                self.cursor.carriage_return();
            }
            (b'H', []) => self.tabs.set(self.cursor.column, true),
            (b'M', []) => self.reverse_index(),
            (b'Z', []) => self.events.reply(identity(None).into()),
            (b'c', []) => self.reset(),
            (b'7', []) => self.save_cursor(),
            (b'8', [b'#']) => self.decaln(),
            (b'8', []) => self.restore_cursor(),
            (b'=', []) => self.modes.insert(Modes::APP_KEYPAD),
            (b'>', []) => self.modes.remove(Modes::APP_KEYPAD),
            _ => {}
        }
    }

    fn osc(&mut self, params: &[&[u8]], bell: bool) {
        let Some(&command) = params.first() else { return };
        let text = |parts: &[&[u8]]| {
            parts
                .iter()
                .filter_map(|part| std::str::from_utf8(part).ok())
                .collect::<Vec<_>>()
                .join(";")
        };
        match command {
            b"0" | b"2" if params.len() >= 2 => {
                let title = text(&params[1..]).trim().to_string();
                self.titles.set(title.clone());
                self.events.push(Event::Title(Some(title)));
            }
            b"8" if params.len() >= 3 => {
                let uri = text(&params[2..]);
                self.cursor.link = (!uri.is_empty()).then(|| {
                    let id = std::str::from_utf8(params[1])
                        .ok()
                        .and_then(|options| options.split(':').find_map(|option| option.strip_prefix("id=")))
                        .map(str::to_string);
                    Arc::new(Link { id, uri })
                });
            }
            b"133" if params.len() >= 2 => self.mark(&params[1..]),
            b"7" if params.len() >= 2 => self.marks.set_directory(text(&params[1..]).as_bytes()),
            b"4" | b"10" | b"11" | b"12" if params.len() >= 2 => {
                let command = std::str::from_utf8(command)
                    .ok()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(4);
                self.palette.set(command, &params[1..], bell, &mut self.events);
            }
            b"104" | b"110" | b"111" | b"112" => {
                let command = std::str::from_utf8(command)
                    .ok()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(104);
                self.palette.reset(command, &params[1..]);
            }
            b"52" if params.len() >= 3 && params[2] == b"?" => {
                if self.clipboard_read {
                    let clipboard = params[1].first().copied().unwrap_or(b'c');
                    let terminator = if bell { "\x07" } else { "\x1b\\" };
                    self.events.push(Event::ClipboardLoad(clipboard, terminator));
                }
            }
            b"7501" if params.len() >= 2 => self.records.report(&text(&params[1..]), bell, &mut self.events),
            b"1337" if params.len() >= 2 => self.iterm(&params[1..]),
            b"99" if params.len() >= 2 => {
                let metadata = String::from_utf8_lossy(params[1]);
                self.notifications
                    .receive(&metadata, &text(&params[2..]), &mut self.events);
            }
            b"52" if params.len() >= 3 => {
                let clipboard = params[1].first().copied().unwrap_or(b'c');
                if let Some(text) = base64(params[2]).and_then(|bytes| String::from_utf8(bytes).ok()) {
                    self.events.push(Event::ClipboardStore(clipboard, text));
                }
            }
            _ => {}
        }
    }

    fn dcs(&mut self, params: &Params, intermediates: &[u8], private: Option<u8>, action: u8, data: &[u8]) {
        if action == b'q' && intermediates.is_empty() && private.is_none() {
            self.sixel(params, data);
        }
    }

    fn apc(&mut self, data: &[u8]) {
        if let Some(command) = data.strip_prefix(b"G") {
            self.graphics_command(command);
        } else if let Some(body) = data.strip_prefix(b"25a1;") {
            let loader = self.loads.loader().map(|loader| &**loader);
            self.glyphs.command(body, loader, &mut self.events);
        } else if let Some(body) = data.strip_prefix(b"ratty;g;") {
            self.ratty_command(body);
        }
    }

    fn halted(&self) -> bool {
        self.loads.waiting()
    }
}

impl Terminal {
    fn set_private_mode(&mut self, mode: u16, on: bool) {
        match mode {
            3 => {
                // DECCOLM: a terminal has no 132-column font, but the region resets and the screen clears as the mode
                // says.
                self.set_scrolling_region(1, None);
                let blank = self.blank();
                self.grid.reset_rows(0..self.size.lines, blank);
                return;
            }
            1000 | 1002 | 1003 => self.modes.remove(Modes::MOUSE),
            1005 => self.modes.remove(Modes::SGR_MOUSE),
            1006 => self.modes.remove(Modes::UTF8_MOUSE),
            1049 if on != self.modes.contains(Modes::ALT_SCREEN) => return self.swap_alt(),
            1049 if on => {
                // xterm saves the cursor and clears the alternate screen again when it already shows.
                self.save_cursor();
                let blank = self.blank();
                self.grid.reset_rows(0..self.size.lines, blank);
                self.cursor.wrap_pending = false;
                return;
            }
            // xterm restores the cursor on leaving even when the main screen already shows.
            1049 => return self.restore_cursor(),
            _ => {}
        }
        if let Some(flag) = Modes::private(mode) {
            self.modes.set(flag, on);
        }
        if mode == 6 {
            self.goto(0, 0);
        }
    }

    /// REP: the last printed character `count` times more.
    fn repeat_preceding(&mut self, count: u16) {
        if let Some(c) = self.preceding {
            for _ in 0..count {
                self.input(c);
            }
        }
    }
}

/// DA1, or DA2 for `>`: the terminal's identity, as `alacritty_terminal` gives it.
fn identity(private: Option<u8>) -> &'static str {
    if private.is_some() {
        "\x1b[>0;1;1c"
    } else {
        "\x1b[?62;4;22c"
    }
}

/// DSR: the answer to 5, the terminal's status, and to 6, where the cursor is.
fn device_status(which: u16, cursor: &super::Cursor) -> Option<String> {
    match which {
        5 => Some("\x1b[0n".into()),
        6 => Some(format!("\x1b[{};{}R", cursor.line + 1, cursor.column + 1)),
        _ => None,
    }
}

/// The bytes of standard base64 `text`, as OSC 52 carries them.
pub(super) fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0;
    for &c in text.iter().filter(|&&c| c != b'=' && !c.is_ascii_whitespace()) {
        buffer = (buffer << 6) | u32::from(value(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_reads_with_and_without_padding() {
        assert_eq!(super::base64(b"aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(super::base64(b"aGk"), Some(b"hi".to_vec()));
        assert_eq!(super::base64(b"!!"), None);
    }
}
