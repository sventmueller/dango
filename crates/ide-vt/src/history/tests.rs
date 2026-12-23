use super::*;
use crate::color::Color;

/// A table in which every number below 1000 is a style of its own.
fn table() -> Styles {
    let mut styles = Styles::default();
    for n in 1..1000u16 {
        let [high, low] = n.to_be_bytes();
        styles.intern(Style {
            fg: Color::Rgb(high, low, 0),
            ..Style::default()
        });
    }
    styles
}

fn row(text: &str, columns: usize, style: u16) -> Row {
    let mut row = Row::new(columns, StyleId(0));
    for (cell, c) in row.cells.iter_mut().zip(text.chars()) {
        cell.c = c;
        cell.style = StyleId(style);
    }
    row.touch_all();
    row
}

/// Whether `read` shows what `original` showed: characters, flags, styles, extras and serial.
fn same(read: &Row, original: &Row, styles: &Styles) -> bool {
    read.cells.len() == original.cells.len()
        && read.cells.iter().zip(&original.cells).all(|(a, b)| {
            a.c == b.c && a.flags == b.flags && read.style(a.style, styles) == original.style(b.style, styles)
        })
        && read.extras == original.extras
        && read.serial == original.serial
}

#[test]
fn a_stored_row_reads_back_the_same_open_and_packed() {
    let styles = table();
    let mut wide = row("ab€😀 x", 200, 3);
    wide.cells[2].flags = CellFlags::WIDE;
    wide.cells[3].flags = CellFlags::WIDE_SPACER;
    wide.cells[199] = Cell {
        c: 'z',
        style: StyleId(700),
        flags: CellFlags::WRAPPED,
    };
    wide.extra_mut(1).zero_width.push('\u{301}');
    wide.serial = 42;
    let mut coloured = Row::new(30, StyleId(5));
    coloured.cells[0].c = 'q';
    coloured.touch(1);
    for original in [wide, row("", 80, 0), row("    ", 4, 9), coloured] {
        let mut history = History::from_rows([original.clone()], &styles);
        assert!(same(&history.get(0).unwrap(), &original, &styles));
        assert_eq!(history.pack(0, usize::MAX), 1);
        assert!(same(&history.get(0).unwrap(), &original, &styles));
        assert_eq!(history.serials().next(), Some(original.serial));
        assert!(same(&history.pop_front().unwrap(), &original, &styles));
        assert!(history.is_empty());
    }
}

#[test]
fn rows_fill_pages_and_a_full_history_drops_whole_pages_and_reuses_their_memory() {
    let styles = table();
    let mut history = History::default();
    for n in 0..3000 {
        history.push_back(&row(&format!("line {n}"), 200, 1), &styles);
    }
    assert_eq!(history.len(), 3000);
    assert_eq!(history.pages.len(), 3);
    for _ in 0..1024 {
        history.drop_front();
    }
    assert_eq!(history.pages.len(), 2);
    assert!(history.spare.capacity() > 0);
    assert_eq!(history.get(0).unwrap().text().trim_end(), "line 1024");
    assert_eq!(history.pop_back().unwrap().text().trim_end(), "line 2999");
    assert_eq!(history.len(), 1975);
}

#[test]
fn packing_keeps_the_newest_rows_works_in_steps_and_saves_most_of_the_memory() {
    let styles = table();
    let mut history = History::from_rows(
        (0..3000).map(|n| row(&format!("line {n}: some output"), 200, 1)),
        &styles,
    );
    let open = history.bytes();
    assert_eq!(history.pack(900, 1), 1024);
    assert_eq!(history.pack(900, 1), 1024);
    assert_eq!(history.pack(900, 1), 0, "the newest page holds rows of the newest 900");
    assert!(history.pages[1].packed && !history.pages[2].packed);
    let packed = history.bytes();
    assert!(packed * 2 < open, "{packed} of {open} bytes");
    let read = history.get(10).unwrap();
    assert_eq!(read.text().trim_end(), "line 10: some output");
    assert_eq!(read.style(read.cells[0].style, &styles), styles.get(StyleId(1)));
    history.freeze(&styles);
    let read = history.get(10).unwrap();
    assert_eq!(read.text().trim_end(), "line 10: some output");
    assert_eq!(
        read.style(read.cells[0].style, &Styles::default()),
        styles.get(StyleId(1)),
        "a frozen page reads without the terminal's table"
    );
}

/// `History::bytes` counted anew from the pages.
fn measured(history: &History) -> usize {
    history
        .pages
        .iter()
        .map(|page| {
            let extras: usize = page.lines.iter().map(|line| extras_bytes(&line.extras)).sum();
            assert_eq!(extras, page.extra_bytes);
            page.bytes()
        })
        .sum()
}

#[test]
fn the_bytes_are_counted_as_rows_come_go_and_pack() {
    let styles = table();
    let mut history = History::default();
    let check = |history: &History, when: &str| assert_eq!(history.bytes(), measured(history), "{when}");
    for n in 0..2500 {
        let mut written = row(
            &format!("line {n} {}", "y".repeat(n % 150)),
            200,
            1 + u16::try_from(n % 5).unwrap(),
        );
        if n % 3 == 0 {
            written.extra_mut(2).zero_width.push('\u{301}');
            written.extra_mut(4).zero_width = "\u{301}".repeat(12).as_str().into();
        }
        history.push_back(&written, &styles);
    }
    check(&history, "pushed");
    assert!(history.bytes() > 0);
    assert!(history.open_pages(600) > 1);
    history.pack(600, 1);
    check(&history, "packed a step");
    assert!(history.pack(600, usize::MAX) > 0);
    check(&history, "packed");
    assert_eq!(history.open_pages(600), 0);
    assert!(
        history.spare.capacity() > 0,
        "a packed page's memory waits for the next page"
    );
    history.freeze(&styles);
    check(&history, "frozen");
    assert!(history.pages[0].packed, "freezing keeps a packed page packed");
    history.clear_last_flag(CellFlags::WRAPPED);
    check(&history, "a flag cleared");
    for _ in 0..1100 {
        history.drop_front();
    }
    check(&history, "dropped");
    while history.len() > 3 {
        history.pop_back();
    }
    check(&history, "taken");
    history.release_spare();
    assert_eq!(history.spare.capacity(), 0);
    history.clear();
    check(&history, "cleared");
    assert_eq!(history.bytes(), 0);
}

#[test]
fn each_page_keeps_its_own_styles_so_the_history_holds_more_colours_than_a_table_can() {
    let mut history = History::default();
    let mut styles = Styles::default();
    let colour = |n: u32| {
        let [_, r, g, b] = n.to_be_bytes();
        Style {
            fg: Color::Rgb(r, g, b),
            ..Style::default()
        }
    };
    for n in 0..1000u32 {
        // The terminal has the pages numbered anew before its table changes.
        history.freeze(&styles);
        styles = Styles::default();
        let mut written = Row::new(100, StyleId(0));
        for (column, cell) in written.cells.iter_mut().enumerate() {
            cell.c = 'x';
            cell.style = styles.intern(colour(n * 100 + u32::try_from(column).unwrap())).unwrap();
        }
        written.touch_all();
        history.push_back(&written, &styles);
    }
    assert_eq!(history.len(), 1000);
    for n in [0u32, 499, 999] {
        let read = history.get(usize::try_from(n).unwrap()).unwrap();
        for column in [0usize, 57, 99] {
            let shown = read.style(read.cells[column].style, &styles);
            assert_eq!(shown, colour(n * 100 + u32::try_from(column).unwrap()));
        }
    }
}
