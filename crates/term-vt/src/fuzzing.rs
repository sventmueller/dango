//! Entry points for the fuzz targets in `fuzz/`.

use crate::scan::Scanner;

/// Feeds `bytes` to the scanner in pieces of the size the first byte picks, and checks that the pieces find exactly
/// the marks the whole output finds at once.
pub fn scan(bytes: &[u8]) {
    let Some((&first, rest)) = bytes.split_first() else {
        return;
    };
    let mut pieces = Scanner::new();
    let mut found = Vec::new();
    for piece in rest.chunks(usize::from(first % 32) + 1) {
        pieces.feed(piece);
        found.extend(pieces.take_events());
    }
    let mut whole = Scanner::new();
    whole.feed(rest);
    assert_eq!(found, whole.take_events(), "pieces of {}", usize::from(first % 32) + 1);
}

/// The rows of history of the terminal target: several of the history's pages.
const HISTORY: usize = 6000;

/// Feeds `bytes` to a terminal whose size the first two bytes pick and whose history holds several pages: the output
/// up to where the third byte cuts it is written as often as the fourth says, so that a short case fills the history,
/// then the terminal is resized and the rest written. Each case ends as the owner treats a terminal, in ways the last
/// byte picks: snapshots of the view scrolled back, a selection and a search over the history before and after it is
/// packed, and a resize that rewraps the packed history. Only a panic, a hang, a runaway allocation or a packed history that reads differently
/// fails (F183).
pub fn terminal(bytes: &[u8]) {
    let [columns, lines, cut, times, rest @ ..] = bytes else {
        return;
    };
    let size = |c: u8, l: u8| crate::Size {
        columns: usize::from(c % 200) + 1,
        lines: usize::from(l % 60) + 1,
    };
    let mut terminal = crate::Terminal::new(size(*columns, *lines), HISTORY);
    terminal.allow_clipboard_read(true);
    let cut = usize::from(*cut).min(rest.len());
    for _ in 0..=*times {
        terminal.advance(&rest[..cut]);
    }
    terminal.resize(size(*lines, *columns));
    terminal.advance(&rest[cut..]);
    let _ = terminal.take_events();
    look_through(&mut terminal, rest.last().copied().unwrap_or(0));
}

/// Scrolls back as far as `pick` says, reads the view, selects and searches before and after packing the history,
/// and resizes as `pick` says.
fn look_through(terminal: &mut crate::Terminal, pick: u8) {
    use crate::search::{self, Options};
    use crate::selection::{Anchor, Kind, Selection, Side};
    let history = terminal.grid().history.len();
    let back = usize::from(pick) * 37 % (history + 1);
    terminal.grid_mut().scroll_view(isize::try_from(back).unwrap_or(0));
    snapshot(terminal);
    let grid = terminal.grid();
    let last = grid.global_of_view(grid.lines() - 1);
    let first = last.saturating_sub(u64::from(pick) * 8).max(grid.dropped);
    let selection = Selection {
        kind: [Kind::Simple, Kind::Block, Kind::Word, Kind::Line][usize::from(pick % 4)],
        start: (
            Anchor {
                line: first,
                column: usize::from(pick) % grid.columns(),
            },
            Side::Left,
        ),
        end: (
            Anchor {
                line: last,
                column: grid.columns() - 1,
            },
            Side::Right,
        ),
    };
    let options = Options {
        regex: true,
        case_sensitive: pick & 1 == 0,
        whole_word: pick & 2 == 0,
    };
    let Ok(expression) = search::compile([r"e", r"\w+\s", r"[^ ]{3}$"][usize::from(pick % 3)], options) else {
        return;
    };
    let read = |terminal: &crate::Terminal| {
        let grid = terminal.grid();
        (selection.text(grid), search::find_all(grid, &expression, 256))
    };
    let open = read(terminal);
    terminal.pack_history(usize::MAX);
    assert_eq!(open, read(terminal), "the packed history reads differently");
    snapshot(terminal);
    terminal.resize(crate::Size {
        columns: usize::from(pick % 97) + 2,
        lines: usize::from(pick % 41) + 1,
    });
    snapshot(terminal);
}

/// Reads the view as a snapshot does: each cell's style, the images, the 3D objects and the marks.
fn snapshot(terminal: &crate::Terminal) {
    let grid = terminal.grid();
    for line in 0..grid.lines() {
        if let Some(row) = grid.view_row(line) {
            for cell in &row.cells {
                let _ = terminal.cell_style(&row, cell.style);
            }
        }
    }
    let _ = terminal.visible_images();
    let _ = terminal.visible_objects();
    let _ = terminal.marks();
}

/// Reads `bytes` as kitty graphics commands and the text between them, so that only a panic, a hang or a runaway
/// allocation fails (E27): the first two bytes pick the cell's pixels, then pieces end at `0xff`; a piece starting
/// with `0xfe` is written as it is, any other is a command whose payload after its first `;` is sent in base64. The
/// loader reads any file and decodes any picture to one of a size the picture's first bytes pick. A piece starting
/// with `0xfd` is an iTerm2 `OSC 1337` whose file after its first `:` is sent in base64, one with `0xfc` the
/// parameters and data of a sixel image, one with `0xfb` a Glyph Protocol message after `25a1;`, and one with `0xfa`
/// a registration in `glyf`, `colrv0` or `colrv1`, as its next byte picks, of the rest in base64, and one with
/// `0xf9` a Ratty model in OBJ, STL or GLB, as its next byte picks, sent in base64 and placed.
pub fn graphics(bytes: &[u8]) {
    let [width, height, rest @ ..] = bytes else {
        return;
    };
    let mut terminal = crate::Terminal::new(crate::Size { columns: 40, lines: 12 }, 50);
    terminal.set_cell_pixels(u32::from(*width % 40) + 1, u32::from(*height % 60) + 1);
    terminal.set_graphics_loader(std::sync::Arc::new(AnyFile));
    for (index, piece) in rest.split(|&b| b == 0xff).enumerate() {
        match piece.split_first() {
            Some((0xfe, text)) => terminal.advance(text),
            Some((0xfb, message)) => {
                let mut command = b"\x1b_25a1;".to_vec();
                command.extend_from_slice(message);
                command.extend_from_slice(b"\x1b\\");
                terminal.advance(&command);
            }
            Some((0xf9, rest)) => {
                let (format, payload) = rest.split_first().map_or((0, &[][..]), |(&f, p)| (f, p));
                let format = ["obj", "stl", "glb"][usize::from(format % 3)];
                let register = format!(
                    "\x1b_ratty;g;r;id=1;fmt={format};source=payload;more=0;{}\x1b\\",
                    encode(payload)
                );
                terminal.advance(register.as_bytes());
                terminal.advance(b"\x1b_ratty;g;p;id=1;row=2;col=3;w=4;h=2;animate=1\x1b\\");
                let _ = terminal.visible_objects();
            }
            Some((0xfa, rest)) => {
                let (format, payload) = rest.split_first().map_or((0, &[][..]), |(&f, p)| (f, p));
                let format = ["glyf", "colrv0", "colrv1"][usize::from(format % 3)];
                let command = format!("\x1b_25a1;r;cp=100000;fmt={format};{}\x1b\\", encode(payload));
                terminal.advance(command.as_bytes());
                let _ = terminal.glossary();
            }
            Some((0xfc, sixel)) => {
                let mut command = b"\x1bP".to_vec();
                command.extend_from_slice(sixel);
                command.extend_from_slice(b"\x1b\\");
                terminal.advance(&command);
            }
            Some((0xfd, rest)) => {
                let (arguments, file) = match rest.iter().position(|&b| b == b':') {
                    Some(at) => (&rest[..at], Some(&rest[at + 1..])),
                    None => (rest, None),
                };
                let mut command = b"\x1b]1337;".to_vec();
                command.extend_from_slice(arguments);
                if let Some(file) = file {
                    command.push(b':');
                    command.extend_from_slice(encode(file).as_bytes());
                }
                command.push(0x07);
                terminal.advance(&command);
            }
            _ => {
                let (control, payload) = match piece.iter().position(|&b| b == b';') {
                    Some(at) => (&piece[..at], Some(&piece[at + 1..])),
                    None => (piece, None),
                };
                let mut command = b"\x1b_G".to_vec();
                command.extend_from_slice(control);
                if let Some(payload) = payload {
                    command.push(b';');
                    command.extend_from_slice(encode(payload).as_bytes());
                }
                command.extend_from_slice(b"\x1b\\");
                terminal.advance(&command);
            }
        }
        for image in terminal.visible_images() {
            assert!(
                image.dest.iter().chain(&image.source).all(|v| v.is_finite()),
                "{image:?}"
            );
            assert!(image.dest[2] >= 0.0 && image.dest[3] >= 0.0, "{image:?}");
        }
        if index == 3 {
            terminal.resize(crate::Size { columns: 23, lines: 7 });
        }
    }
    let _ = terminal.take_events();
}

/// A loader that reads every file as some bytes and decodes every picture.
struct AnyFile;

impl crate::graphics::Loader for AnyFile {
    fn read(&self, _medium: crate::graphics::Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
        let length = usize::try_from(size.min(1 << 16)).ok()?;
        let seed = u8::try_from(offset % 251).ok()?;
        (!name.is_empty()).then(|| {
            (0..length)
                .map(|i| seed.wrapping_add(u8::try_from(i % 256).unwrap_or(0)))
                .collect()
        })
    }

    fn decode(&self, bytes: &[u8]) -> Option<crate::graphics::Pixels> {
        let (&w, &h) = (bytes.first()?, bytes.get(1)?);
        let (w, h) = (u32::from(w % 64) + 1, u32::from(h % 64) + 1);
        crate::graphics::Pixels::new(w, h, vec![200; usize::try_from(w * h * 4).ok()?])
    }
}

fn encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(TABLE[usize::try_from(n >> (18 - 6 * i) & 63).unwrap_or(0)]));
        }
    }
    out
}
