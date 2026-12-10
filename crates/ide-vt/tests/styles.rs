//! Styles in the history (E4): its pages keep tables of their own, so a history of more colours than the screens'
//! table can number keeps every colour, also across a resize that rewraps lines between screen and history.

#![expect(
    clippy::unwrap_used,
    clippy::unreachable,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use ide_vt::color::Color;
use ide_vt::{Size, Terminal};

/// The colour number `k` stands for: its three low bytes as red, green and blue.
fn colour(k: u32) -> Color {
    let [_, r, g, b] = k.to_be_bytes();
    Color::Rgb(r, g, b)
}

/// Writes `lines` lines of `width` characters, each in a colour of its own, numbered on from `first`.
fn write(terminal: &mut Terminal, first: u32, lines: u32, width: u32) {
    let mut out = String::new();
    for line in 0..lines {
        for column in 0..width {
            let k = first + line * width + column;
            let Color::Rgb(r, g, b) = colour(k) else { unreachable!() };
            let c = char::from(b'a' + u8::try_from(k % 26).unwrap());
            out.push_str(&format!("\x1b[38;2;{r};{g};{b}m{c}"));
        }
        out.push_str("\x1b[0m\r\n");
    }
    terminal.advance(out.as_bytes());
}

/// Every logical line from the top of the history down, joined over the rows it wraps across: its characters and
/// their colours, blanks at the end left out.
fn logical_lines(terminal: &Terminal) -> Vec<Vec<(char, Color)>> {
    let grid = terminal.grid();
    let mut lines = vec![Vec::new()];
    for index in 0..grid.history().len() + grid.lines() {
        let row = grid.row_in_all(index).unwrap();
        for cell in &row.cells {
            lines
                .last_mut()
                .unwrap()
                .push((cell.c, terminal.cell_style(&row, cell.style).fg));
        }
        if !row.wrapped() {
            let line = lines.last_mut().unwrap();
            while line.last().is_some_and(|(c, _)| *c == ' ') {
                line.pop();
            }
            lines.push(Vec::new());
        }
    }
    lines.retain(|line| !line.is_empty());
    lines
}

fn expected(first: u32, lines: u32, width: u32) -> Vec<Vec<(char, Color)>> {
    (0..lines)
        .map(|line| {
            (0..width)
                .map(|column| {
                    let k = first + line * width + column;
                    (char::from(b'a' + u8::try_from(k % 26).unwrap()), colour(k))
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_history_of_more_colours_than_a_table_numbers_keeps_every_colour() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 10_000);
    write(&mut terminal, 0, 4000, 20);
    assert_eq!(logical_lines(&terminal), expected(0, 4000, 20));
}

#[test]
fn resizing_keeps_the_colours_of_lines_that_rewrap_between_screen_and_history() {
    let mut terminal = Terminal::new(Size { columns: 10, lines: 3 }, 100);
    write(&mut terminal, 0, 6, 25);
    let before = expected(0, 6, 25);
    assert_eq!(logical_lines(&terminal), before);
    for (columns, lines) in [(7, 3), (13, 3), (13, 8), (4, 2), (30, 10)] {
        terminal.resize(Size { columns, lines });
        assert_eq!(
            logical_lines(&terminal),
            before,
            "after resizing to {columns} × {lines}"
        );
    }
    write(&mut terminal, 1000, 2, 25);
    let mut after = before;
    after.extend(expected(1000, 2, 25));
    assert_eq!(logical_lines(&terminal), after, "new output after the resizes");
}
