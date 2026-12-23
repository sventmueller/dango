use ide_vt::{Size, Terminal};

use super::*;
use crate::session::{CellSide, Scroll, SelectionKind};
use crate::snapshot::{Point, Rgb, Snapshot};

fn own(columns: usize, lines: usize, history: usize) -> Own {
    Own::new(Terminal::new(Size { columns, lines }, history))
}

/// The snapshot `own` gives with no row of the last one at hand.
fn full(own: &mut Own, palette: &Palette) -> Snapshot {
    let kept = std::mem::take(&mut own.drawn);
    let snapshot = own.snapshot(palette);
    own.drawn = kept;
    snapshot
}

/// The lines of `now` that do not share their row with the same line of `before`.
fn redrawn(before: &Snapshot, now: &Snapshot) -> Vec<usize> {
    (0..now.lines)
        .filter(|&line| !now.rows[line].shares(&before.rows[line]))
        .collect()
}

#[test]
fn a_snapshot_shares_the_rows_that_did_not_change() {
    let palette = Palette::default();
    let mut own = own(10, 4, 10);
    own.terminal.advance(b"a\r\nb\r\nc\r\nd");
    let first = own.snapshot(&palette);
    own.terminal.advance(b"\x1b[2;1Hx");
    let second = own.snapshot(&palette);
    assert_eq!(redrawn(&first, &second), [1]);
    assert_eq!(second.changed_lines(&first), Some(vec![1]));
    own.terminal.advance(b"\x1b[4;1H\n");
    let scrolled = own.snapshot(&palette);
    for line in 0..3 {
        assert!(
            scrolled.rows[line].shares(&second.rows[line + 1]),
            "line {line} only moved"
        );
    }
    own.select(SelectionKind::Line, Point { line: 0, column: 0 }, CellSide::Left);
    assert_eq!(redrawn(&scrolled, &own.snapshot(&palette)), [0usize; 0]);
}

#[test]
fn a_change_of_colours_draws_every_row_again() {
    let palette = Palette::default();
    let mut own = own(10, 2, 0);
    own.terminal.advance(b"\x1b[31mred");
    let first = own.snapshot(&palette);
    own.terminal
        .advance(b"\x1b]4;9;rgb:01/02/03\x07\x1b]4;1;rgb:01/02/03\x07");
    let changed = own.snapshot(&palette);
    assert_eq!(changed.rows[0][0].fg, Rgb::new(1, 2, 3));
    assert_eq!(redrawn(&first, &changed), [0, 1]);
    let light = Palette {
        background: Rgb::new(250, 250, 250),
        ..palette
    };
    let themed = own.snapshot(&light);
    assert_eq!(themed.rows[1][0].bg, light.background);
    assert_eq!(themed.changed_lines(&changed), None, "the margins change too");
}

#[test]
fn the_screens_do_not_take_each_others_rows() {
    let palette = Palette::default();
    let mut own = own(6, 2, 0);
    own.terminal.advance(b"main");
    assert_eq!(own.snapshot(&palette).visible_text(), ["main", ""]);
    own.terminal.advance(b"\x1b[?1049h\x1b[Halt");
    assert_eq!(own.snapshot(&palette).visible_text(), ["alt", ""]);
    own.terminal.advance(b"\x1b[?1049l");
    assert_eq!(own.snapshot(&palette).visible_text(), ["main", ""]);
}

#[test]
fn a_history_row_that_a_wide_character_no_longer_wraps_into_is_drawn_again() {
    let palette = Palette::default();
    let mut own = own(3, 2, 10);
    own.terminal.advance("ab日\r\n".as_bytes());
    own.scroll(Scroll::Top);
    let before = own.snapshot(&palette);
    assert_eq!(own.terminal.grid().history().len(), 1);
    own.terminal.advance(b"\x1b[Hx");
    let now = own.snapshot(&palette);
    assert_ne!(before.rows[0], now.rows[0], "the history's row lost its spacer");
    assert_eq!(now, full(&mut own, &palette));
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).unwrap_or(0)
    }
}

/// Output that writes, erases, scrolls and switches what a row's look depends on.
fn output(dice: &mut Dice) -> String {
    let (a, b) = (dice.roll(9) + 1, dice.roll(14) + 1);
    match dice.roll(24) {
        0..=2 => format!("text {a}"),
        3..=4 => "\r\n".into(),
        5 => "日本語".into(),
        6 => "e\u{301}👩\u{200d}🚀".into(),
        7 => format!("\x1b[{a};{b}H"),
        8 => format!("\x1b[3{};4{}m", a % 8, b % 8),
        9 => "\x1b[1;4;7m".into(),
        10 => "\x1b[m".into(),
        11 => format!("\x1b[{}J", a % 4),
        12 => format!("\x1b[{}K", a % 3),
        13 => format!("\x1b[{}L", a % 4),
        14 => format!("\x1b[{}M", a % 4),
        15 => format!("\x1b[{}@\x1b[{}P", a % 4, b % 4),
        16 => format!("\x1b[{};{}r", a.min(3), a.min(3) + 2),
        17 => "\x1b[?1049h".into(),
        18 => "\x1b[?1049l".into(),
        19 => format!("\x1b]8;;https://example.com/{a}\x1b\\link\x1b]8;;\x1b\\"),
        20 => format!("\x1b]4;{};rgb:{a}{a}/{a}0/0{a}\x07", b % 16),
        21 => format!("\x1b[38;2;{a};{b};7mrgb"),
        22 => "\x1b[r\x1b[99;1H\n\n\n".into(),
        _ => ["\x1bc", "\x1b#8", "\x1bM", "\x1b]104\x07"][a % 4].into(),
    }
}

/// What the user or the app does to the screen between two frames.
fn act(own: &mut Own, palette: &mut Palette, dice: &mut Dice) {
    let point = Point {
        line: dice.roll(3),
        column: dice.roll(4),
    };
    match dice.roll(12) {
        0 => {
            let size = Size {
                columns: 4 + dice.roll(20),
                lines: 3 + dice.roll(8),
            };
            own.terminal.resize(size);
            own.resizes += 1;
        }
        1 => own.scroll(Scroll::Lines(3)),
        2 => own.scroll(Scroll::Lines(-2)),
        3 => own.scroll([Scroll::Top, Scroll::Bottom][dice.roll(2)]),
        4 => own.select(SelectionKind::Word, point, CellSide::Left),
        5 => own.extend_selection(point, CellSide::Right),
        6 => palette.foreground = Rgb::new(u8::try_from(dice.roll(200)).unwrap_or(0), 9, 9),
        7 => own.terminal.clear_for_user(dice.roll(2) == 0),
        8 => {
            let _ = own.terminal.grid_mut().pack_history(0, usize::MAX);
        }
        _ => {}
    }
}

#[test]
fn snapshots_that_share_rows_equal_full_ones_whatever_happens_to_the_screen() {
    for seed in 1..=60u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut palette = Palette::default();
        let mut own = own(12, 5, 20);
        let mut before = own.snapshot(&palette);
        for step in 0..150 {
            for _ in 0..=dice.roll(4) {
                own.terminal.advance(output(&mut dice).as_bytes());
            }
            act(&mut own, &mut palette, &mut dice);
            let expected = full(&mut own, &palette);
            let now = own.snapshot(&palette);
            assert_eq!(now, expected, "seed {seed}, step {step}");
            if let Some(changed) = now.changed_lines(&before) {
                let differ: Vec<usize> = (0..now.lines)
                    .filter(|&line| now.rows[line] != before.rows[line])
                    .collect();
                assert_eq!(changed, differ, "seed {seed}, step {step}");
            }
            before = now;
        }
    }
}
