//! Sixel images in the terminal (E27, F24): written into cells at the cursor, the cursor below them or, with mode
//! 8452, right of them, DECSDM's top left, and the answers that tell programs sixel is there.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use term_vt::{Event, Size, Terminal};

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 6 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal
}

fn replies(terminal: &mut Terminal) -> Vec<String> {
    terminal
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Reply(bytes) => Some(String::from_utf8(bytes).unwrap()),
            _ => None,
        })
        .collect()
}

/// A red sixel image 15 pixels wide and 24 high: two cells by two at 10 × 20.
const IMAGE: &[u8] = b"\x1bPq\"1;1;15;24#1;2;100;0;0!15~-!15~-!15~-!15~\x1b\\";

#[test]
fn a_sixel_image_fills_cells_at_the_cursor_and_the_cursor_goes_below_it() {
    let mut terminal = terminal();
    terminal.advance(b"ab");
    terminal.advance(IMAGE);
    let drawn = terminal.visible_images();
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].dest, [20.0, 0.0, 15.0, 24.0]);
    assert_eq!(drawn[0].pixels.rgba[..4], [255, 0, 0, 255]);
    assert_eq!((terminal.cursor().line, terminal.cursor().column), (2, 2));
}

#[test]
fn mode_8452_leaves_the_cursor_right_of_the_image_and_decsdm_draws_at_the_top_left() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[?8452h");
    terminal.advance(IMAGE);
    assert_eq!((terminal.cursor().line, terminal.cursor().column), (1, 2));
    let mut terminal = self::terminal();
    terminal.advance(b"\x1b[?80h\x1b[4;6H");
    terminal.advance(IMAGE);
    assert_eq!(terminal.visible_images()[0].dest[..2], [0.0, 0.0]);
    assert_eq!(
        (terminal.cursor().line, terminal.cursor().column),
        (3, 5),
        "the cursor stays"
    );
    terminal.advance(b"\x1b[?80$p");
    assert_eq!(replies(&mut terminal), vec!["\x1b[?80;1$y".to_string()]);
}

#[test]
fn da1_names_sixel_and_xtsmgraphics_gives_registers_and_size() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[c\x1b[?1;1S\x1b[?2;1S\x1b[?3;1S");
    assert_eq!(
        replies(&mut terminal),
        vec![
            "\x1b[?62;4;22c",
            "\x1b[?1;0;1024S",
            "\x1b[?2;0;4096;4096S",
            "\x1b[?3;1S"
        ]
    );
}

#[test]
fn an_image_of_more_than_a_megabyte_is_kept_whole() {
    let mut terminal = terminal();
    let mut image = b"\x1bP0;1q".to_vec();
    image.extend(std::iter::repeat_n(b'$', 1_200_000));
    image.extend(b"#1;2;0;100;0~\x1b\\");
    terminal.advance(&image);
    let drawn = terminal.visible_images();
    assert_eq!(drawn.len(), 1);
    assert_eq!(
        drawn[0].pixels.rgba,
        [
            0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255
        ]
    );
}
