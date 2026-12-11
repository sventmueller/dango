//! A packed history rewraps as the same history unpacked does when all its rows are at hand at once: the rows, their
//! cells, styles, extras and serials, the cursor and the rows dropped.

use std::borrow::Cow;
use std::fmt::Write as _;

use crate::reference::dump;
use crate::term::{Size, Terminal};

const HISTORY: usize = 2500;

/// Lines of many widths, some longer than three rows of 200 columns, with wide characters, combining marks, links
/// and colours, so that rows wrap, wide characters land on the last column and history pages break inside lines.
fn output() -> Vec<u8> {
    let mut out = Vec::new();
    for n in 0..900usize {
        let colour = 31 + n % 7;
        let wide = "中文字".repeat(n % 40);
        let pad = "x".repeat((n * 37) % 520);
        let line = format!(
            "\x1b[1;{colour}m{n}\x1b[0m {wide} e\u{301} \x1b]8;;http://x/{n}\x07link {n}\x1b]8;;\x07 {pad} a\u{308}\r\n"
        );
        out.extend_from_slice(line.as_bytes());
        if n % 97 == 0 {
            out.extend_from_slice(b"\r\n\r\n");
        }
    }
    out.extend_from_slice("tail 中文 waiting at the prompt".as_bytes());
    out
}

/// What a terminal shows and keeps after a resize, beyond the neutral format: extras, serials and counts.
fn state(terminal: &Terminal) -> String {
    let grid = terminal.grid();
    let mut out = dump(terminal, HISTORY);
    let _ = writeln!(
        out,
        "dropped {} written {} offset {}",
        grid.dropped(),
        grid.rows_written(),
        grid.display_offset(),
    );
    for (index, row) in grid
        .history()
        .iter()
        .chain(grid.rows().iter().map(Cow::Borrowed))
        .enumerate()
    {
        let _ = writeln!(out, "row {index} serial {} extras {:?}", row.serial, row.extras);
    }
    out
}

/// A terminal of 200 columns after `bytes`, rewrapping one row at a time, and one rewrapping with all rows at hand.
fn pair(bytes: &[u8], history: usize) -> (Terminal, Terminal) {
    let size = Size {
        columns: 200,
        lines: 24,
    };
    let mut streamed = Terminal::new(size, history);
    let mut whole = Terminal::new(size, history);
    whole.grid_mut().reflow_whole = true;
    streamed.advance(bytes);
    whole.advance(bytes);
    (streamed, whole)
}

fn sizes() -> [Size; 6] {
    [
        Size { columns: 77, lines: 24 },
        Size {
            columns: 131,
            lines: 10,
        },
        Size {
            columns: 250,
            lines: 40,
        },
        Size { columns: 3, lines: 5 },
        Size {
            columns: 199,
            lines: 24,
        },
        Size {
            columns: 200,
            lines: 24,
        },
    ]
}

#[test]
fn a_packed_history_rewraps_page_by_page_as_the_whole_history_does() {
    let (mut streamed, mut whole) = pair(&output(), HISTORY);
    assert!(streamed.grid().history().len() > 1000, "the history spans many pages");
    assert_eq!(state(&streamed), state(&whole));
    for size in sizes() {
        streamed.grid_mut().pack_history(0, usize::MAX);
        streamed.resize(size);
        whole.resize(size);
        assert_eq!(state(&streamed), state(&whole), "at {size:?}");
        let keep = streamed.grid().open_rows(size.lines);
        assert_eq!(
            streamed.grid().history().open_pages(keep),
            0,
            "the rewrapped history is packed beyond its newest rows at {size:?}"
        );
    }
}

#[test]
fn a_full_history_scrolled_back_rewraps_the_same_and_drops_the_same_rows() {
    for history in [0, 7, 300] {
        let (mut streamed, mut whole) = pair(&output(), history);
        for (step, size) in sizes().into_iter().enumerate() {
            let back = 3 * step + 1;
            streamed.grid_mut().scroll_view(isize::try_from(back).unwrap_or(0));
            whole.grid_mut().scroll_view(isize::try_from(back).unwrap_or(0));
            streamed.resize(size);
            whole.resize(size);
            assert_eq!(state(&streamed), state(&whole), "{history} rows at {size:?}");
        }
    }
}

#[test]
fn rewrapping_with_the_cursor_inside_a_wrapped_line_keeps_it_on_its_character() {
    let mut bytes = output();
    bytes.extend_from_slice("x".repeat(450).as_bytes());
    bytes.extend_from_slice(b"\x1b[3A\x1b[9G\x1b7\x1b[2B\x1b[17G");
    let (mut streamed, mut whole) = pair(&bytes, HISTORY);
    for size in sizes() {
        streamed.grid_mut().pack_history(0, usize::MAX);
        streamed.resize(size);
        whole.resize(size);
        assert_eq!(state(&streamed), state(&whole), "at {size:?}");
    }
    streamed.advance(b"\x1b8");
    whole.advance(b"\x1b8");
    assert_eq!(state(&streamed), state(&whole), "the saved cursor");
}
