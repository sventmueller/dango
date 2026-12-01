//! iTerm2's inline images (E27, F24): written into cells at the cursor, sized as `width`, `height` and
//! `preserveAspectRatio` say, sent whole or in parts, and gone from each cell text is written over.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::sync::Arc;

use term_vt::graphics::{Loader, Medium, Pixels};
use term_vt::{Size, Terminal};

/// A loader that decodes `IMG`, a width, a height and the file's length in four bytes as a picture of that size,
/// and nothing else.
struct StandIn;

impl Loader for StandIn {
    fn read(&self, _medium: Medium, _name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        None
    }

    fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
        let (&[w, h], rest) = bytes.strip_prefix(b"IMG")?.split_first_chunk::<2>()?;
        let length = u32::from_le_bytes(*rest.first_chunk::<4>()?);
        (usize::try_from(length).ok()? == bytes.len()).then_some(())?;
        Pixels::new(
            u32::from(w),
            u32::from(h),
            vec![255; usize::from(w) * usize::from(h) * 4],
        )
    }
}

fn picture(width: u8, height: u8, length: usize) -> Vec<u8> {
    let mut bytes = b"IMG".to_vec();
    bytes.extend([width, height]);
    bytes.extend(u32::try_from(length.max(9)).unwrap().to_le_bytes());
    bytes.resize(length.max(9), 0);
    bytes
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[usize::try_from(n >> (18 - 6 * i) & 63).unwrap()]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 6 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.set_graphics_loader(Arc::new(StandIn));
    terminal
}

fn file(arguments: &str, bytes: &[u8]) -> Vec<u8> {
    format!("\x1b]1337;File={arguments}:{}\x07", base64(bytes)).into_bytes()
}

fn shown(terminal: &Terminal) -> Vec<([f64; 4], [f64; 4])> {
    terminal
        .visible_images()
        .iter()
        .map(|image| (image.dest, image.source))
        .collect()
}

#[test]
fn an_inline_file_fills_cells_at_the_cursor_and_leaves_it_after_the_image() {
    let mut terminal = terminal();
    terminal.advance(b"ab");
    terminal.advance(&file("name=eC5wbmc=;size=9;inline=1", &picture(20, 40, 9)));
    assert_eq!(
        shown(&terminal),
        vec![([20.0, 0.0, 20.0, 40.0], [0.0, 0.0, 20.0, 40.0])]
    );
    assert_eq!((terminal.cursor().line, terminal.cursor().column), (1, 4));
    terminal.advance(&file("size=9", &picture(20, 40, 9)));
    assert_eq!(shown(&terminal).len(), 1, "a file not shown inline is not taken");
}

#[test]
fn width_height_and_aspect_ratio_size_the_image() {
    let mut terminal = terminal();
    terminal.advance(&file("inline=1;width=4", &picture(20, 40, 9)));
    assert_eq!(
        shown(&terminal)[0].0,
        [0.0, 0.0, 40.0, 80.0],
        "four cells wide, as tall as its shape asks"
    );
    let mut terminal = self::terminal();
    terminal.advance(&file(
        "inline=1;width=50%;height=30px;preserveAspectRatio=0",
        &picture(20, 40, 9),
    ));
    assert_eq!(shown(&terminal)[0].0, [0.0, 0.0, 100.0, 30.0], "stretched");
    let mut terminal = self::terminal();
    terminal.advance(&file("inline=1;width=4;height=1", &picture(20, 40, 9)));
    assert_eq!(
        shown(&terminal)[0].0,
        [0.0, 0.0, 10.0, 20.0],
        "kept in shape within its cells"
    );
    let mut terminal = self::terminal();
    terminal.advance(&file("inline=1", &picture(250, 50, 9)));
    assert_eq!(
        shown(&terminal)[0].0,
        [0.0, 0.0, 200.0, 40.0],
        "an image wider than the screen shrinks to fit"
    );
}

#[test]
fn text_over_a_cell_takes_its_part_and_erasing_the_screen_all() {
    let mut terminal = terminal();
    terminal.advance(&file("inline=1", &picture(20, 40, 9)));
    terminal.advance(b"\x1b[HX");
    let parts = shown(&terminal);
    assert_eq!(
        parts,
        vec![
            ([10.0, 0.0, 10.0, 20.0], [10.0, 0.0, 10.0, 20.0]),
            ([0.0, 20.0, 20.0, 20.0], [0.0, 20.0, 20.0, 20.0]),
        ]
    );
    terminal.advance(b"\x1b[2J");
    assert!(shown(&terminal).is_empty());
}

#[test]
fn an_image_scrolls_into_the_history_with_its_cells() {
    let mut terminal = terminal();
    terminal.advance(&file("inline=1", &picture(20, 40, 9)));
    terminal.advance(b"\r\n\r\n\r\n\r\n\r\n\r\n");
    assert!(shown(&terminal).is_empty());
    terminal.grid_mut().scroll_view(3);
    assert_eq!(shown(&terminal).len(), 1);
}

#[test]
fn a_file_in_parts_and_one_longer_than_other_strings_show_too() {
    let mut terminal = terminal();
    let encoded = base64(&picture(10, 20, 200_000));
    terminal.advance(b"\x1b]1337;MultipartFile=inline=1;size=200000\x07");
    for part in encoded.as_bytes().chunks(1000) {
        terminal.advance(format!("\x1b]1337;FilePart={}\x07", std::str::from_utf8(part).unwrap()).as_bytes());
    }
    terminal.advance(b"\x1b]1337;FileEnd\x07");
    assert_eq!(shown(&terminal).len(), 1);
    terminal.advance(b"\r\n");
    terminal.advance(&file("inline=1", &picture(10, 20, 200_000)));
    assert_eq!(shown(&terminal).len(), 2, "200 kB in one string are not cut at 64 KiB");
}

#[test]
fn an_image_at_the_end_of_a_line_survives_reflow() {
    let mut terminal = terminal();
    terminal.advance(b"0123456789012345678");
    terminal.advance(b"\x1b[1;18H");
    terminal.advance(&file("inline=1", &picture(20, 20, 9)));
    terminal.resize(Size { columns: 10, lines: 6 });
    let area: f64 = shown(&terminal).iter().map(|(dest, _)| dest[2] * dest[3]).sum();
    assert!((area - 400.0).abs() < 0.5, "{:?}", shown(&terminal));
}
