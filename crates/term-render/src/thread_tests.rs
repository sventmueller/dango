//! A frame that moves the cursor at a coloured prompt waits for the colours made for its cursor (O66).

use std::time::{Duration, Instant};

use term_session::{Cell, CellFlags, Cursor, CursorShape, Damage, InputModes, Point};

use super::*;
use crate::tint::{Kind, Span, Tint};

fn at(column: usize) -> Point {
    Point { line: 1, column }
}

/// A prompt line with the cursor at `column`, as the echo of a key leaves it.
fn frame(column: usize) -> Snapshot {
    let theme = crate::palette::theme(true, false);
    let empty = Cell {
        ch: ' ',
        zero_width: vec![],
        fg: theme.palette.foreground,
        bg: theme.palette.background,
        underline_color: None,
        flags: CellFlags::default(),
        hyperlink: None,
    };
    Snapshot {
        columns: 20,
        lines: 3,
        rows: vec![vec![empty; 20]; 3],
        cursor: Cursor {
            point: at(column),
            shape: CursorShape::Block,
            visible: true,
            blinking: false,
            wide: false,
        },
        selection: None,
        display_offset: 0,
        history: 0,
        damage: Damage::Full,
        background: theme.palette.background,
        modes: InputModes::default(),
        images: Default::default(),
        glyphs: Default::default(),
        objects: Default::default(),
        camera: Default::default(),
    }
}

/// The colours of a command typed from column 2 up to the cursor at `column`, as the main thread hands them over.
fn coloured(column: usize) -> OverlayState {
    OverlayState {
        tint: Some(Tint {
            start: at(2),
            cursor: at(column),
            spans: vec![Span {
                chars: 0..column - 2,
                kind: Some(Kind::Command),
                unknown: false,
            }],
        }),
        ..OverlayState::default()
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn an_echo_waits_for_the_colours_of_its_line_and_shows_with_them() {
    let (shown, echo) = (coloured(4), frame(5));
    let start = Instant::now();
    let mut hold = Hold::default();
    let mut armed = 0;
    assert!(
        hold.waits(&shown, Some(&echo), start, || armed += 1),
        "drawn at once, the echo shows its line without colours for a display frame"
    );
    assert!(hold.waits(&shown, Some(&echo), start + ms(1), || armed += 1));
    assert_eq!(armed, 1, "one timer draws the frame should the main thread not answer");
    let answer = coloured(5);
    assert!(!hold.waits(&answer, Some(&echo), start + ms(1), || armed += 1));
    assert!(!overlay_behind(&answer, &echo), "the picture has the line's colours");
    assert!(!hold.waits(&answer, Some(&frame(5)), start + ms(2), || armed += 1));
    assert_eq!(armed, 1);
}

#[test]
fn a_busy_main_thread_delays_the_echo_by_the_hold_at_most() {
    let (shown, echo) = (coloured(4), frame(5));
    let start = Instant::now();
    let mut hold = Hold::default();
    assert!(hold.waits(&shown, Some(&echo), start, || {}));
    assert!(!hold.waits(&shown, Some(&echo), start + HOLD_MAX, || {}));
    assert!(!hold.waiting(), "a surface that gave up waiting draws at once again");
    assert!(
        hold.waits(&shown, Some(&frame(6)), start + HOLD_MAX + ms(5), || {}),
        "the next echo waits anew"
    );
}

#[test]
fn only_colours_or_a_suggestion_for_another_cursor_hold_a_frame() {
    let echo = frame(5);
    assert!(!overlay_behind(&OverlayState::default(), &echo));
    assert!(!overlay_behind(&coloured(5), &echo));
    assert!(overlay_behind(&coloured(4), &echo));
    let suggested = OverlayState {
        ghost: Some((at(4), "s -la".to_string())),
        ..OverlayState::default()
    };
    assert!(overlay_behind(&suggested, &echo));
    let mut scrolled = frame(5);
    scrolled.display_offset = 3;
    assert!(
        !overlay_behind(&coloured(4), &scrolled),
        "nothing shows at a prompt scrolled out of view"
    );
    let mut hold = Hold::default();
    assert!(!hold.waits(&coloured(4), None, Instant::now(), || {}));
}
